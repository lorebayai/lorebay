use lorebay_core::{Caller, CliSignInEndReason, TenantError, TenantKind, delete_tenant};
use lorebay_storage::{ErasureRecord, journal_entry};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use uuid::Uuid;

use super::access::tenant_kind;
use super::stored::{stored_id, stored_time};
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::entity::{agent_sign_in, session};
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::device_sign_in_request::DeviceSignInRequestRepository;
use crate::repository::oauth_code::OauthCodeRepository;
use crate::repository::person_sign_in::PersonSignInRepository;
use crate::repository::refresh_token_history::RefreshTokenHistoryRepository;
use crate::repository::session::SessionRepository;
use crate::repository::setup_link::SetupLinkRepository;
use crate::repository::setup_link_confirm::SetupLinkConfirmRepository;

#[derive(Debug, Error)]
pub enum TenantDeletionError {
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error(transparent)]
    Unavailable(#[from] anyhow::Error),
}

#[derive(Clone, Copy)]
pub(super) enum CliTenantEnding {
    Erase,
    Retain {
        now: i64,
        reason: CliSignInEndReason,
    },
}

#[derive(Clone, Debug)]
pub(super) enum AgentTenantEnding {
    Purge,
    Retain(super::agent_ending::AgentEnding),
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

pub(super) use super::agent_ending::end_connections as end_agent_sign_ins;

/// Clears refresh history for already-locked person sign-in parents, then marks live ones ended.
pub(crate) async fn end_person_sign_ins(
    transaction: &DatabaseTransaction,
    sign_in_ids: &[Uuid],
    now: i64,
    reason: CliSignInEndReason,
) -> Result<Vec<Uuid>, DbErr> {
    if sign_in_ids.is_empty() {
        return Ok(Vec::new());
    }
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_person_sign_ins(sign_in_ids)
        .await?;
    PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .end_by_ids(sign_in_ids, stored_time(now)?, reason)
        .await
}

/// Deletes refresh history for already-locked person sign-in parents, then physically deletes them.
pub(crate) async fn erase_person_sign_ins(
    transaction: &DatabaseTransaction,
    sign_in_ids: &[Uuid],
) -> Result<u64, DbErr> {
    if sign_in_ids.is_empty() {
        return Ok(0);
    }
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_person_sign_ins(sign_in_ids)
        .await?;
    PersonSignInRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_ids(sign_in_ids)
        .await
}

/// Locks a browser session FOR UPDATE, clears its refresh history, and marks it ended.
pub(super) async fn end_browser_session(
    transaction: &DatabaseTransaction,
    session_id: Uuid,
    now: i64,
    reason: &str,
) -> Result<bool, DbErr> {
    let sessions = SessionRepository::builder().connection(transaction).build();
    let Some(session) = sessions.lock_for_update(session_id).await? else {
        return Ok(false);
    };
    end_locked_browser_session(transaction, &session, now, reason).await
}

/// Clears refresh history and marks an already-locked browser session ended.
pub(super) async fn end_locked_browser_session(
    transaction: &DatabaseTransaction,
    session: &session::Model,
    now: i64,
    reason: &str,
) -> Result<bool, DbErr> {
    if session.ended_at.is_some() {
        return Ok(false);
    }
    RefreshTokenHistoryRepository::builder()
        .connection(transaction)
        .build()
        .delete_by_sessions(&[session.id])
        .await?;
    let ended = SessionRepository::builder()
        .connection(transaction)
        .build()
        .end(session.id, stored_time(now)?, reason)
        .await?;
    Ok(ended > 0)
}

pub(super) async fn end_tenant_credentials(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    scope: (Uuid, Option<Uuid>),
    cli_ending: CliTenantEnding,
    agent_ending: AgentTenantEnding,
) -> Result<(), DbErr> {
    let (tenant_id, account_id) = scope;
    let agent_rows = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_in_tenant_for_update(tenant_id, account_id)
        .await?;
    let agent_ids = agent_rows.iter().map(|row| row.id).collect::<Vec<_>>();
    let person_repo = PersonSignInRepository::builder()
        .connection(transaction)
        .build();
    let person_rows = match cli_ending {
        CliTenantEnding::Erase => {
            person_repo
                .lock_in_tenant_for_update(tenant_id, account_id)
                .await?
        }
        CliTenantEnding::Retain { .. } => {
            person_repo
                .lock_in_tenant_for_no_key_update(tenant_id, account_id)
                .await?
        }
    };
    let person_ids = person_rows
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    if let AgentTenantEnding::Retain(ending) = &agent_ending {
        end_scoped_agent_connections(library, transaction, &agent_rows, ending).await?;
    }
    finish_agent_scope(library, transaction, scope, &agent_ids, agent_ending).await?;
    OauthCodeRepository::builder()
        .connection(transaction)
        .build()
        .delete_in_tenant(tenant_id, account_id)
        .await?;
    match cli_ending {
        CliTenantEnding::Erase => {
            erase_person_sign_ins(transaction, &person_ids).await?;
        }
        CliTenantEnding::Retain { now, reason } => {
            end_person_sign_ins(transaction, &person_ids, now, reason).await?;
        }
    }
    DeviceSignInRequestRepository::builder()
        .connection(transaction)
        .build()
        .delete_in_tenant(tenant_id, account_id)
        .await?;
    if account_id.is_none() {
        delete_setup_links(transaction, tenant_id).await?;
    }
    Ok(())
}

async fn delete_setup_links(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
) -> Result<(), DbErr> {
    SetupLinkConfirmRepository {
        connection: transaction,
    }
    .delete_in_tenant(tenant_id)
    .await?;
    SetupLinkRepository {
        connection: transaction,
    }
    .delete_in_tenant(tenant_id)
    .await
}

async fn end_scoped_agent_connections(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    rows: &[agent_sign_in::Model],
    ending: &super::agent_ending::AgentEnding,
) -> Result<(), DbErr> {
    for row in rows {
        if end_agent_sign_ins(transaction, &[row.id], ending.clone()).await? > 0 {
            super::agent_notices::append_connection_notice(library, transaction, row, ending)
                .await
                .map_err(|error| DbErr::Custom(error.to_string()))?;
        }
    }
    Ok(())
}

async fn finish_agent_scope(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    (tenant_id, account_id): (Uuid, Option<Uuid>),
    agent_ids: &[Uuid],
    agent_ending: AgentTenantEnding,
) -> Result<(), DbErr> {
    match agent_ending {
        AgentTenantEnding::Purge => {
            crate::repository::agent_session::AgentSessionRepository::builder()
                .connection(transaction)
                .build()
                .delete_tenant(tenant_id)
                .await?;
            lorebay_core::delete_tenant_agent_deliveries(transaction, tenant_id).await?;
            crate::repository::agent_sign_in_agent::AgentSignInAgentRepository::builder()
                .connection(transaction)
                .build()
                .delete_tenant(tenant_id)
                .await?;
            crate::repository::consent_hand_off::ConsentHandOffRepository::builder()
                .connection(transaction)
                .build()
                .delete_tenant(tenant_id)
                .await?;
            OauthCodeRepository::builder()
                .connection(transaction)
                .build()
                .delete_by_agent_sign_ins(agent_ids)
                .await?;
            RefreshTokenHistoryRepository::builder()
                .connection(transaction)
                .build()
                .delete_by_agent_sign_ins(agent_ids)
                .await?;
            AgentSignInRepository::builder()
                .connection(transaction)
                .build()
                .delete_by_ids(agent_ids)
                .await?;
            crate::repository::agent::AgentRepository::builder()
                .connection(transaction)
                .build()
                .delete_tenant(tenant_id)
                .await?;
        }
        AgentTenantEnding::Retain(ending) => {
            retain_agents(library, transaction, (tenant_id, account_id), &ending).await?;
        }
    }
    Ok(())
}

async fn retain_agents(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    (tenant, account): (Uuid, Option<Uuid>),
    ending: &super::agent_ending::AgentEnding,
) -> Result<(), DbErr> {
    let mut agents = crate::repository::agent::AgentRepository::builder()
        .connection(transaction)
        .build()
        .disconnect_in_tenant(tenant, account, ending)
        .await?;
    agents.sort_by_key(|agent| agent.id);
    let ids = agents.iter().map(|agent| agent.id).collect::<Vec<_>>();
    crate::repository::agent_sign_in_agent::AgentSignInAgentRepository::builder()
        .connection(transaction)
        .build()
        .end_agents(tenant, &ids, ending.at, ending.actor)
        .await?;
    super::agent_notices::append_agent_notices(library, transaction, &agents, ending)
        .await
        .map_err(|error| DbErr::Custom(error.to_string()))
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
    match lorebay_core::lock_tenant_for_deletion(transaction, tenant_id).await {
        Ok(_) | Err(TenantError::NotFound) => {}
        Err(error) => return Err(error.into()),
    }
    if let Some(stored) = stored_id(tenant_id) {
        end_tenant_credentials(
            &state.library,
            transaction,
            (stored, None),
            CliTenantEnding::Erase,
            AgentTenantEnding::Purge,
        )
        .await?;
    }
    let outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            delete_tenant(write, caller, tenant_id, kind, &state.erasure)
                .await
                .map_err(TenantDeletionError::from)
        })
        .await?;
    Ok(PreparedWrite::from(outcome))
}
