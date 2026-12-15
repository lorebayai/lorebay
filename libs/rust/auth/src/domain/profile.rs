use lorebay_http::{Claim, IdempotencyError, KeyedWrite, RecordedOutcome, claim_write};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use lorebay_core::{
    PersonDetails, PersonError, TenantDetails, TenantError, TenantKind, TenantSlug, WriteOperation,
    change_tenant, lock_tenant_for_rename, tenants_by_id,
};
use lorebay_database::begin_read;
use lorebay_types::unix_millis;
use sea_orm::ActiveValue::{NotSet, Set, Unchanged};
use sea_orm::{ActiveEnum as _, DatabaseTransaction, DbErr, IntoActiveModel};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::account::account_scoped_record;
use super::account_change::read_personal_slug;
use super::account_deletion::refuse_deleted_account;
use super::primary_key;
use super::stored::stored_time;
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::account_store::AccountFeature;
use crate::entity::{account, account_change};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::{AccountChangeKind, AccountChangeRepository};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProfileChange {
    #[builder(default = None)]
    pub name: Option<String>,
    #[builder(default = None)]
    pub username: Option<TenantSlug>,
    /// Marks the account's suggested username confirmed.
    #[builder(default = false)]
    pub confirm_username: bool,
}

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error(transparent)]
    Idempotency(#[from] IdempotencyError),
    #[error("account not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
    #[error("Usernames can't be changed on this server.")]
    UsernameFixed,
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
    change_profile_keyed(state, account_id, change, None).await
}

pub(crate) async fn change_profile_keyed(
    state: &AuthState,
    account_id: Uuid,
    change: ProfileChange,
    keyed: Option<&KeyedWrite>,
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
        let prepared = write_profile_change(state, &transaction, account_id, change).await?;
        if let Some(run) = run {
            run.record(
                &transaction,
                &RecordedOutcome {
                    status: 200_u16,
                    result_ids: vec![account_id],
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

/// Reads the account row and its Personal namespace slug from the same snapshot.
pub(crate) async fn read_profile(
    state: &AuthState,
    account_id: Uuid,
) -> Result<(account::Model, String), ProfileError> {
    let transaction = begin_read(state.database.connection()).await?;
    let account = AccountRepository::builder()
        .connection(&transaction)
        .build()
        .by_id(account_id)
        .await?
        .ok_or(ProfileError::NotFound)?;
    refuse_deleted_account(&transaction, account.id).await?;
    let username = read_personal_slug(&transaction, account.namespace_tenant_id).await?;
    transaction.commit().await?;
    Ok((account, username))
}

const MAX_NAME_CHARS: usize = 100;

async fn write_profile_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    change: ProfileChange,
) -> Result<PreparedWrite<bool>, ProfileError> {
    let accounts = AccountRepository::builder().connection(transaction).build();
    let account = accounts
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(ProfileError::NotFound)?;
    refuse_deleted_account(transaction, account.id).await?;
    if let Some(ref name) = change.name {
        validate_name(name)?;
    }
    let target_name = change.name.as_deref().unwrap_or(&account.name);
    let name_changed = target_name != account.name;
    let confirming = change.confirm_username && account.username_confirmed_at.is_none();
    let personal_id = account.namespace_tenant_id.to_string();
    let new_username =
        resolve_new_username(transaction, account_id, &personal_id, change.username).await?;
    let username_changed = new_username.is_some();
    if username_changed && change.confirm_username && !confirming {
        let features = state.identity.account_store.capabilities().features;
        if !features.contains(&AccountFeature::UsernameChange) {
            return Err(ProfileError::UsernameFixed);
        }
    }
    let propagate = name_changed || username_changed;
    if !propagate && !confirming {
        return Ok(PreparedWrite::empty(false));
    }
    let locked_name = if username_changed {
        let tenant = lock_tenant_for_rename(transaction, &personal_id).await?;
        Some(tenant.name)
    } else {
        None
    };
    let now = stored_time(unix_millis(state.clock.now()).map_err(anyhow::Error::from)?)?;
    if propagate {
        AccountChangeRepository::builder()
            .connection(transaction)
            .build()
            .upsert_or_restart(profile_change_model(account_id, now))
            .await?;
    }
    accounts
        .update(account_profile_update(
            account_id,
            name_changed.then_some(target_name),
            confirming,
            now,
        ))
        .await?;
    let prepared = commit_profile_change(
        state,
        transaction,
        account_id,
        &personal_id,
        locked_name.zip(new_username),
    )
    .await?;
    Ok(prepared.with_value(propagate))
}

fn validate_name(name: &str) -> Result<(), PersonError> {
    if name.chars().count() > MAX_NAME_CHARS {
        return Err(PersonError::InvalidName);
    }
    PersonDetails::new(name.to_owned(), name.to_owned())?;
    Ok(())
}

async fn resolve_new_username(
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    personal_id: &str,
    username: Option<TenantSlug>,
) -> Result<Option<TenantSlug>, ProfileError> {
    let Some(slug) = username else {
        return Ok(None);
    };
    let personal = tenants_by_id(transaction, from_ref(&personal_id.to_owned()))
        .await?
        .remove(personal_id)
        .ok_or_else(|| anyhow::anyhow!("missing personal namespace for account {account_id}"))?;
    Ok((slug.as_str() != personal.slug).then_some(slug))
}

async fn commit_profile_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    personal_id: &str,
    rename: Option<(String, TenantSlug)>,
) -> Result<PreparedWrite<()>, ProfileError> {
    let profile_record = account_scoped_record(
        WriteOperation::ChangeProfile,
        account_id,
        "account",
        account_id,
    );
    let Some((tenant_name, slug)) = rename else {
        return Ok(PreparedWrite::records((), vec![profile_record]));
    };
    let details = TenantDetails::new(tenant_name, slug).map_err(TenantError::from)?;
    let mut outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            change_tenant(write, None, personal_id, details, TenantKind::Personal).await?;
            Ok::<_, ProfileError>(())
        })
        .await?;
    outcome.records.insert(0, profile_record);
    Ok(PreparedWrite::from(outcome))
}

fn profile_change_model(
    account_id: Uuid,
    now: DateTime<FixedOffset>,
) -> account_change::ActiveModel {
    account_change::Model {
        id: primary_key(),
        account_id,
        kind: AccountChangeKind::Profile.to_value(),
        revision: 1,
        finished_tenant_id: None,
        created_at: now,
        updated_at: now,
    }
    .into_active_model()
}

fn account_profile_update(
    id: Uuid,
    name: Option<&str>,
    confirming: bool,
    now: DateTime<FixedOffset>,
) -> account::ActiveModel {
    account::ActiveModel {
        id: Unchanged(id),
        name: name.map_or(NotSet, |name| Set(name.to_owned())),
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
