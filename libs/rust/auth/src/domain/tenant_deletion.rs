use lorebay_core::{Caller, TenantError, TenantKind, delete_tenant};
use lorebay_storage::{ErasureRecord, journal_entry};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use uuid::Uuid;

use super::access::tenant_kind;
use super::stored::stored_id;
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::setup_link::SetupLinkRepository;

#[derive(Debug, Error)]
pub enum TenantDeletionError {
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

impl From<DbErr> for TenantDeletionError {
    fn from(error: DbErr) -> Self {
        Self::Unavailable(error.into())
    }
}

/// Deletes an organization tenant, erases its scope key, ends its sign-ins and journals the erasure.
/// Refuses personal namespaces; re-erases and journals an already deleted tenant.
pub async fn delete_org_tenant(
    state: &AuthState,
    caller: Option<&Caller>,
    tenant_id: &str,
) -> Result<(), TenantDeletionError> {
    let transaction = state.database.begin_write().await?;
    let result = prepare_org_deletion(state, &transaction, caller, tenant_id).await;
    let record = finish_write(&state.library, transaction, result, "org tenant deletion").await?;
    journal_entry(&state.database, state.blobs.as_ref(), &record)
        .await
        .map_err(|error| TenantDeletionError::Unavailable(error.into()))?;
    Ok(())
}

pub(super) async fn delete_tenant_credentials(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    account_id: Option<Uuid>,
) -> Result<(), DbErr> {
    DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build()
        .delete_in_tenant(tenant_id, account_id)
        .await?;
    OauthCodeRepository::builder()
        .connection(transaction)
        .build()
        .delete_in_tenant(tenant_id, account_id)
        .await?;
    AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .delete_in_tenant(tenant_id, account_id)
        .await?;
    PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .delete_in_tenant(tenant_id, account_id)
        .await?;
    if account_id.is_none() {
        SetupLinkRepository::builder()
            .connection(transaction)
            .build()
            .delete_in_tenant(tenant_id)
            .await?;
    }
    Ok(())
}

async fn prepare_org_deletion(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: Option<&Caller>,
    tenant_id: &str,
) -> Result<PreparedWrite<ErasureRecord>, TenantDeletionError> {
    let kind = match stored_id(tenant_id) {
        Some(_) => tenant_kind(transaction, tenant_id).await?,
        None => TenantKind::Org,
    };
    let outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            delete_tenant(write, caller, tenant_id, kind, &state.erasure)
                .await
                .map_err(TenantDeletionError::from)
        })
        .await?;
    if let Some(stored) = stored_id(tenant_id) {
        delete_tenant_credentials(transaction, stored, None).await?;
    }
    Ok(PreparedWrite::from(outcome))
}
