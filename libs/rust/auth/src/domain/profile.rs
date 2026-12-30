use lorebay_http::{Claim, IdempotencyError, KeyedWrite, RecordedOutcome, claim_write};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use jiff::tz::TimeZone;
use lorebay_core::{
    AccountCall, CallerError, PersonDetails, PersonError, Tenant, TenantDetails, TenantError,
    TenantKind, TenantSlug, WriteOperation, change_tenant, check_changed, check_length,
    lock_tenant_for_rename, tenants_by_id,
};
use lorebay_database::begin_read;
use lorebay_messages::{Message, message};
use lorebay_types::unix_millis;
use sea_orm::ActiveValue::{NotSet, Set, Unchanged};
use sea_orm::{ActiveEnum as _, DatabaseTransaction, DbErr, IntoActiveModel};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::account::account_scoped_record;
use super::account_change::read_personal_slug;
use super::account_deletion::refuse_inactive_account;
use super::primary_key;
use super::stored::stored_time;
use super::write::{PreparedWrite, finish_write};
use crate::account_store::AccountFeature;
use crate::entity::{account, account_change, account_email_change};
use crate::inbound::usernames::is_fallback_username;
use crate::problem::time_zone_message;
use crate::repository::account::AccountRepository;
use crate::repository::account_change::{AccountChangeKind, AccountChangeRepository};
use crate::repository::account_email_change::AccountEmailChangeRepository;
use crate::{AuthState, messages};

#[derive(Clone, Debug)]
pub(crate) struct ProfileSnapshot {
    pub account: account::Model,
    pub username: String,
    pub email_change: Option<account_email_change::Model>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProfileChange {
    #[builder(default = None)]
    pub name: Option<String>,
    #[builder(default = None)]
    pub username: Option<TenantSlug>,
    #[builder(default = None)]
    pub time_zone: Option<String>,
    /// Marks the account's suggested username confirmed.
    #[builder(default = false)]
    pub confirm_username: bool,
}

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", self.message().english())]
    AccountStopped,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("{}", self.message().english())]
    InvalidTimeZone,
    #[error("account not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    UsernameFixed,
}

impl ProfileError {
    pub(crate) fn message(&self) -> Message {
        match self {
            Self::AccountStopped => CallerError::AccountStopped.message(),
            Self::Caller(error) => error.message(),
            Self::Idempotency(error) => error.message(),
            Self::InvalidTimeZone => time_zone_message(),
            Self::Person(error) => error.message(),
            Self::Tenant(error) => error.message(),
            Self::UsernameFixed => message!(messages, "profile-username-fixed"),
            Self::AccountDeleted | Self::NotFound | Self::Unavailable(_) => Message::default(),
        }
    }
}

impl From<AccessError> for ProfileError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AgentSponsorDeparted(sentence) => {
                Self::Unavailable(anyhow::anyhow!(sentence))
            }
            AccessError::AgentEnded { reason, .. } => {
                Self::Unavailable(anyhow::anyhow!("This tool connection ended: {reason}"))
            }
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::AccountStopped => Self::AccountStopped,
            AccessError::Database(error) => Self::Unavailable(error.into()),
            AccessError::Tenant(error) => Self::Tenant(error),
            AccessError::Internal(error) => Self::Unavailable(error),
            AccessError::Unauthorized => Self::Unavailable(anyhow::anyhow!(error)),
        }
    }
}

impl From<DbErr> for ProfileError {
    fn from(error: DbErr) -> Self {
        Self::Unavailable(error.into())
    }
}

/// Changes an account's profile in one write and schedules propagation for name or username changes.
pub async fn change_profile(
    state: &AuthState,
    account_id: Uuid,
    change: ProfileChange,
) -> Result<(), ProfileError> {
    change_profile_keyed(state, account_id, change, None, None).await
}

pub(crate) async fn change_profile_keyed(
    state: &AuthState,
    account_id: Uuid,
    change: ProfileChange,
    keyed: Option<&KeyedWrite>,
    call: Option<AccountCall>,
) -> Result<(), ProfileError> {
    let transaction = state.database.begin_write().await?;
    let claim = match keyed {
        Some(keyed) => Some(claim_write(&transaction, keyed).await),
        None => None,
    };
    if matches!(claim, Some(Ok(Claim::Recorded(_)))) {
        transaction.rollback().await.map_err(anyhow::Error::from)?;
        read_profile(state, account_id).await?;
        return Ok(());
    }
    let result = async {
        let run = match claim.transpose()? {
            Some(Claim::Fresh(run)) => Some(run),
            _ => None,
        };
        let prepared = write_profile_change(state, &transaction, account_id, change, call).await?;
        if let Some(run) = run {
            run.record(
                &transaction,
                &RecordedOutcome {
                    status: 200_u16,
                    result_ids: vec![account_id],
                    erasure_entry_id: None,
                },
            )
            .await?;
        }
        Ok::<_, ProfileError>(prepared)
    }
    .await;
    let changed = finish_write(&state.library, transaction, result, "profile change").await?;
    if changed {
        state.identity.account_changes.notify_one();
    }
    Ok(())
}

/// Reads the account row, its Personal namespace slug, and any live pending email change from one snapshot.
pub(crate) async fn read_profile(
    state: &AuthState,
    account_id: Uuid,
) -> Result<ProfileSnapshot, ProfileError> {
    let transaction = begin_read(state.database.connection()).await?;
    let account = AccountRepository::builder()
        .connection(&transaction)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(ProfileError::NotFound)?;
    refuse_inactive_account(&transaction, account.id).await?;
    let username = read_personal_slug(&transaction, account.namespace_tenant_id).await?;
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    let email_change = AccountEmailChangeRepository::builder()
        .connection(&transaction)
        .build()
        .live_by_account(account.id, now)
        .await?;
    transaction.commit().await?;
    Ok(ProfileSnapshot {
        account,
        username,
        email_change,
    })
}

async fn write_profile_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    change: ProfileChange,
    call: Option<AccountCall>,
) -> Result<PreparedWrite<bool>, ProfileError> {
    let account = lock_profile_account(state, transaction, account_id, call).await?;
    let accounts = AccountRepository::builder().connection(transaction).build();
    let time_zone = resolve_time_zone(change.time_zone.as_deref(), &account.time_zone)?;
    if let Some(ref name) = change.name {
        validate_name_form(name)?;
        check_changed(
            name,
            Some(&account.name),
            state.library.settings().core.texts.name,
        )
        .map_err(PersonError::NameTooLong)?;
    }
    let unconfirmed = account.username_confirmed_at.is_none();
    let accepting = change.confirm_username && unconfirmed;
    let personal_id = account.namespace_tenant_id.to_string();
    let (current_slug, new_username) =
        resolve_new_username(transaction, account_id, &personal_id, change.username).await?;
    let username_changed = new_username.is_some();
    require_username_change(state, username_changed && !accepting)?;
    // A name the person chooses is theirs to keep, so only an untouched suggestion is ever freed.
    let confirming = accepting || (username_changed && unconfirmed);
    let target_name = resolve_target_name(
        &account.name,
        change.name.as_deref(),
        current_slug.as_deref(),
        new_username.as_ref(),
        confirming,
    );
    let name_changed = target_name != account.name;
    let propagate = name_changed || username_changed;
    if !propagate && time_zone.is_none() && !confirming {
        return Ok(PreparedWrite::empty(false));
    }
    let locked = if propagate {
        Some(lock_tenant_for_rename(transaction, &personal_id).await?)
    } else {
        None
    };
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    if propagate {
        let rename = locked.as_ref().zip(new_username.as_ref());
        schedule_propagation(transaction, &account, rename, now).await?;
    }
    let details = locked
        .map(|tenant| renamed_tenant(tenant, target_name, new_username.as_ref()))
        .transpose()?;
    accounts
        .update(account_profile_update(
            account_id,
            name_changed.then_some(target_name),
            time_zone.as_deref(),
            confirming,
            now,
        ))
        .await?;
    let prepared =
        commit_profile_change(state, transaction, account_id, &personal_id, details).await?;
    Ok(prepared.with_value(propagate))
}

fn resolve_time_zone(
    requested: Option<&str>,
    current: &str,
) -> Result<Option<String>, ProfileError> {
    let Some(value) = requested else {
        return Ok(None);
    };
    let zone = validate_time_zone(value)?;
    Ok((zone != current).then_some(zone))
}

fn renamed_tenant(
    current: Tenant,
    name: &str,
    new_username: Option<&TenantSlug>,
) -> Result<TenantDetails, TenantError> {
    let slug = match new_username {
        Some(slug) => slug.clone(),
        None => TenantSlug::stored(current.slug)?,
    };
    Ok(TenantDetails::new(name.to_owned(), slug)?)
}

async fn schedule_propagation(
    transaction: &DatabaseTransaction,
    account: &account::Model,
    rename: Option<(&Tenant, &TenantSlug)>,
    now: DateTime<FixedOffset>,
) -> Result<(), ProfileError> {
    let changes = AccountChangeRepository::builder()
        .connection(transaction)
        .build();
    let pending = changes
        .profile_by_account(account.id)
        .await?
        .and_then(|change| change.release_slug);
    // Only a suggestion the person never confirmed is given up.
    let suggestion = rename
        .filter(|_| account.username_confirmed_at.is_none())
        .map(|(tenant, _)| tenant.slug.clone());
    // Taking the suggestion back keeps it.
    let release_slug = pending
        .or(suggestion)
        .filter(|slug| rename.is_none_or(|(_, new)| new.as_str() != slug));
    changes
        .upsert_or_restart(profile_change_model(account.id, release_slug, now))
        .await?;
    Ok(())
}

pub(crate) fn validate_name_form(name: &str) -> Result<(), PersonError> {
    PersonDetails::new(name.to_owned(), name.to_owned())?;
    Ok(())
}

pub(crate) fn validate_name(name: &str, limit: usize) -> Result<(), PersonError> {
    validate_name_form(name)?;
    check_length(name, limit).map_err(PersonError::NameTooLong)?;
    Ok(())
}

fn resolve_target_name<'a>(
    account_name: &'a str,
    requested_name: Option<&'a str>,
    current_slug: Option<&str>,
    new_username: Option<&'a TenantSlug>,
    confirming: bool,
) -> &'a str {
    if let Some(name) = requested_name {
        return name;
    }
    if confirming
        && let Some(slug) = new_username
        && current_slug.is_some_and(|current| account_name == current)
        && is_fallback_username(account_name)
    {
        return slug.as_str();
    }
    account_name
}

async fn resolve_new_username(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    personal_id: &str,
    username: Option<TenantSlug>,
) -> Result<(Option<String>, Option<TenantSlug>), ProfileError> {
    let Some(slug) = username else {
        return Ok((None, None));
    };
    let personal = tenants_by_id(transaction, from_ref(&personal_id.to_owned()))
        .await?
        .remove(personal_id)
        .ok_or_else(|| anyhow::anyhow!("missing personal namespace for account {account_id}"))?;
    let next = (slug.as_str() != personal.slug).then_some(slug);
    Ok((Some(personal.slug), next))
}

async fn commit_profile_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    personal_id: &str,
    rename: Option<TenantDetails>,
) -> Result<PreparedWrite<()>, ProfileError> {
    let profile_record = account_scoped_record(
        WriteOperation::ChangeProfile,
        account_id,
        "account",
        account_id,
    );
    let Some(details) = rename else {
        return Ok(PreparedWrite::records((), vec![profile_record]));
    };
    let mut outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            change_tenant(write, None, personal_id, details, TenantKind::Personal).await?;
            Ok::<_, ProfileError>(())
        })
        .await?;
    outcome.records.push(profile_record);
    Ok(PreparedWrite::from(outcome))
}

fn profile_change_model(
    account_id: Uuid,
    release_slug: Option<String>,
    now: DateTime<FixedOffset>,
) -> account_change::ActiveModel {
    account_change::Model {
        id: primary_key(),
        account_id,
        kind: AccountChangeKind::Profile.to_value(),
        revision: 1,
        finished_tenant_id: None,
        operator_act_id: None,
        release_slug,
        created_at: now,
        updated_at: now,
    }
    .into_active_model()
}

fn account_profile_update(
    id: Uuid,
    name: Option<&str>,
    time_zone: Option<&str>,
    confirming: bool,
    now: DateTime<FixedOffset>,
) -> account::ActiveModel {
    account::ActiveModel {
        id: Unchanged(id),
        name: name.map_or(NotSet, |name| Set(name.to_owned())),
        time_zone: time_zone.map_or(NotSet, |zone| Set(zone.to_owned())),
        username_confirmed_at: if confirming { Set(Some(now)) } else { NotSet },
        updated_at: Set(now),
        ..Default::default()
    }
}

pub async fn person_time_zone(
    database: &lorebay_database::Database,
    person_id: &str,
) -> anyhow::Result<Option<String>> {
    Ok(AccountRepository::builder()
        .connection(database.connection())
        .build()
        .person_time_zone(person_id)
        .await?)
}

pub(crate) fn validate_time_zone(value: &str) -> Result<String, ProfileError> {
    TimeZone::get(value)
        .ok()
        .and_then(|zone| zone.iana_name().map(str::to_owned))
        .ok_or(ProfileError::InvalidTimeZone)
}

pub(crate) async fn lock_profile_account(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    call: Option<AccountCall>,
) -> Result<account::Model, ProfileError> {
    if let Some(call) = &call {
        state
            .library
            .allow_account_call(transaction, call)
            .await??;
    }
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account = accounts
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(ProfileError::NotFound)?;
    refuse_inactive_account(transaction, account.id).await?;
    if call.is_some() {
        state
            .library
            .allow_account_write(transaction, account_id, WriteOperation::ChangeProfile)
            .await??;
    }
    Ok(account)
}

fn require_username_change(state: &AuthState, changing: bool) -> Result<(), ProfileError> {
    if changing
        && !state
            .identity
            .account_store
            .capabilities()
            .features
            .contains(&AccountFeature::UsernameChange)
    {
        return Err(ProfileError::UsernameFixed);
    }
    Ok(())
}
