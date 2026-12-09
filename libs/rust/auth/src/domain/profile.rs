use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use lorebay_core::{
    PersonDetails, PersonError, TenantDetails, TenantError, TenantSlug, WriteOperation,
    change_tenant, lock_tenant_for_rename, tenants_by_id,
};
use lorebay_types::now_millis;
use sea_orm::ActiveValue::{Set, Unchanged};
use sea_orm::{ActiveEnum as _, DatabaseTransaction, DbErr, IntoActiveModel};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::AccessError;
use super::account::account_scoped_record;
use super::account_deletion::refuse_deleted_account;
use super::primary_key;
use super::stored::stored_time;
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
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
}

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("account not found")]
    NotFound,
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

impl From<AccessError> for ProfileError {
    fn from(error: AccessError) -> Self {
        match error {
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

/// Changes an account's name and username in one bounded write and schedules tenant propagation.
pub async fn change_profile(
    state: &AuthState,
    account_id: Uuid,
    change: ProfileChange,
) -> Result<(), ProfileError> {
    let transaction = state.database.begin_write().await?;
    let result = write_profile_change(state, &transaction, account_id, change).await;
    let changed = finish_write(&state.library, transaction, result, "profile change").await?;
    if changed {
        state.identity.account_changes.notify_one();
    }
    Ok(())
}

const MAX_NAME_CHARS: usize = 100;

async fn write_profile_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    account_id: Uuid,
    change: ProfileChange,
) -> Result<PreparedWrite<bool>, ProfileError> {
    let account = AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update(account_id)
        .await?
        .ok_or(ProfileError::NotFound)?;
    refuse_deleted_account(transaction, account.id).await?;
    if let Some(ref name) = change.name {
        validate_name(name)?;
    }
    let target_name = change.name.as_deref().unwrap_or(&account.name);
    let name_changed = target_name != account.name;
    let personal_id = account.namespace_tenant_id.to_string();
    let new_username =
        resolve_new_username(transaction, account_id, &personal_id, change.username).await?;
    if !name_changed && new_username.is_none() {
        return Ok(PreparedWrite::empty(false));
    }
    let locked_name = if new_username.is_some() {
        Some(
            lock_tenant_for_rename(transaction, &personal_id)
                .await?
                .name,
        )
    } else {
        None
    };
    let now = stored_time(now_millis().map_err(anyhow::Error::from)?)?;
    AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .upsert_or_restart(profile_change_model(account_id, now))
        .await?;
    if name_changed {
        AccountRepository::builder()
            .connection(transaction)
            .build()
            .update(account_name_update(account_id, target_name, now))
            .await?;
    }
    commit_profile_change(
        state,
        transaction,
        account_id,
        &personal_id,
        locked_name.zip(new_username),
    )
    .await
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
) -> Result<PreparedWrite<bool>, ProfileError> {
    let profile_record = account_scoped_record(
        WriteOperation::ChangeProfile,
        account_id,
        "account",
        account_id,
    );
    let Some((tenant_name, slug)) = rename else {
        return Ok(PreparedWrite::records(true, vec![profile_record]));
    };
    let details = TenantDetails::new(tenant_name, slug).map_err(TenantError::from)?;
    let mut outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            change_tenant(write, None, personal_id, details).await?;
            Ok::<_, ProfileError>(())
        })
        .await?;
    outcome.records.insert(0, profile_record);
    Ok(PreparedWrite::from(outcome).with_value(true))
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

fn account_name_update(id: Uuid, name: &str, now: DateTime<FixedOffset>) -> account::ActiveModel {
    account::ActiveModel {
        id: Unchanged(id),
        name: Set(name.to_owned()),
        updated_at: Set(now),
        ..Default::default()
    }
}
