use crate::repository::personal_token::PersonalTokenRepository;
use lorebay_core::{
    Caller, CallerError, CliSignInEndReason, Preview, Tenant, TenantError, TenantKind, Write,
    WriteAsk, WriteOperation, WriteSubject, delete_tenant, lock_tenant_for_deletion,
    require_live_tenant, tenant_content_counts_in, tenants_by_id,
};
use lorebay_storage::{ErasureRecord, journal_entry};
use lorebay_types::unix_millis;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::access::{AccessError, linked_caller_person, tenant_kind};
use super::account_deletion::refuse_inactive_account;
use super::personal_token_lifecycle;
use super::stored::{stored_id, stored_time};
use super::write::{PreparedWrite, finish_write};
use crate::AuthState;
use crate::entity::{agent_sign_in, person_sign_in, personal_token, session};
use crate::repository::account::AccountRepository;
use crate::repository::account_person::AccountPersonRepository;
use crate::repository::agent::AgentRepository;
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

/// Unerased content and the people and distinct agents that would lose live access.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeletionCounts {
    pub spaces: u64,
    pub goals: u64,
    pub tasks: u64,
    pub knowledge_entries: u64,
    pub files: u64,
    pub people: u64,
    pub agents: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TenantDeletionPreview {
    pub counts: DeletionCounts,
    pub host: Preview,
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OrgDeletion<'a> {
    pub caller: Option<&'a Caller>,
    pub tenant_id: &'a str,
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

/// Deletes an org, ends its sign-ins and journals the erasure. A caller needs an active link in a live org.
/// Only the server path (`None`) can re-erase a deleted org, until the purge removes its rows;
/// after that it answers not found.
pub async fn delete_org_tenant(
    state: &AuthState,
    caller: Option<&Caller>,
    tenant_id: &str,
) -> Result<(), TenantDeletionError> {
    let transaction = state.database.begin_write().await?;
    let result = state
        .library
        .run_write_in_transaction(&transaction, async |write| {
            delete_org_tenant_in_write(state, write, caller, tenant_id).await
        })
        .await
        .map(PreparedWrite::from);
    let record = finish_write(&state.library, transaction, result, "org tenant deletion").await?;
    let limit = state.settings.storage_timeout;
    journal_entry(&state.database, state.blobs.as_ref(), limit, &record)
        .await
        .map_err(|error| TenantDeletionError::Unavailable(error.into()))?;
    Ok(())
}

/// Reads projected erasure counts and the host's preview without locking or writing.
pub async fn preview_delete_tenant(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
    tenant_id: &str,
) -> Result<TenantDeletionPreview, TenantDeletionError> {
    if caller.tenant_id != tenant_id {
        return Err(TenantError::NotFound.into());
    }
    let tenant = live_tenant_for_preview(transaction, tenant_id).await?;
    caller.person().map_err(TenantError::from)?;
    let held = held_caller(transaction, caller).await?;
    require_org(transaction, tenant_id, tenant.name).await?;
    state
        .library
        .allow_write_caller_policy(transaction, &held, WriteOperation::DeleteTenant)
        .await?
        .map_err(TenantError::from)?;
    preview_org_deletion(state, transaction, Some(&held), tenant_id).await
}

/// Reads projected erasure counts and the host's preview without a caller or policy checks.
pub async fn preview_delete_tenant_by_server(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    tenant_id: &str,
) -> Result<TenantDeletionPreview, TenantDeletionError> {
    let tenant = live_tenant_for_preview(transaction, tenant_id).await?;
    require_org(transaction, tenant_id, tenant.name).await?;
    preview_org_deletion(state, transaction, None, tenant_id).await
}

async fn live_tenant_for_preview(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
) -> Result<Tenant, TenantDeletionError> {
    tenants_by_id(transaction, &[tenant_id.to_owned()])
        .await?
        .remove(tenant_id)
        .ok_or(TenantError::NotFound)
        .map_err(Into::into)
}

async fn preview_org_deletion(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: Option<&Caller>,
    tenant_id: &str,
) -> Result<TenantDeletionPreview, TenantDeletionError> {
    let counts = deletion_counts(state, transaction, tenant_id).await?;
    let host = state
        .library
        .preview_entitlements(
            transaction,
            &WriteAsk {
                operation: WriteOperation::DeleteTenant,
                caller,
                space_id: None,
                subject: Some(WriteSubject::Tenant(tenant_id)),
            },
        )
        .await?;
    Ok(TenantDeletionPreview { counts, host })
}

/// Run as the first operation of a host write and roll back on error.
/// Call `LibraryState::finish_write`, then `journal_entry` with the returned record after commit.
pub async fn delete_org_tenant_in_write(
    state: &AuthState,
    write: &mut Write<'_>,
    caller: Option<&Caller>,
    tenant_id: &str,
) -> Result<ErasureRecord, TenantDeletionError> {
    delete_org_tenant_checked_in_write(
        state,
        write,
        OrgDeletion { caller, tenant_id },
        async |_| Ok(()),
        async |_| Ok(()),
    )
    .await
}

/// Run first, roll back on error, finish with `LibraryState::finish_write`, then journal the returned record.
/// `check` takes host locks and rechecks blockers before Entitlements. Put host role rules there to read
/// roles under the locks, since Entitlements receives the caller's role from before locking.
/// `confirm` checks freshness before ending sign-ins. Claim the key with `claim_write` to keep sign-in locks last.
pub async fn delete_org_tenant_checked_in_write(
    state: &AuthState,
    write: &mut Write<'_>,
    OrgDeletion { caller, tenant_id }: OrgDeletion<'_>,
    check: impl AsyncFnOnce(&DatabaseTransaction) -> Result<(), TenantDeletionError>,
    confirm: impl AsyncFnOnce(&DatabaseTransaction) -> Result<(), TenantDeletionError>,
) -> Result<ErasureRecord, TenantDeletionError> {
    let kind = if let Some(caller) = caller {
        if caller.tenant_id != tenant_id {
            return Err(TenantError::NotFound.into());
        }
        caller.person().map_err(TenantError::from)?;
        write
            .ask_caller_policy(caller, WriteOperation::DeleteTenant)
            .await?
            .map_err(TenantError::from)?;
        lock_deleting_caller(state, write.transaction(), caller).await?;
        TenantKind::Org
    } else {
        let transaction = write.transaction();
        let kind = if stored_id(tenant_id).is_some() {
            tenant_kind(transaction, tenant_id).await?
        } else {
            TenantKind::Org
        };
        match lock_tenant_for_deletion(transaction, tenant_id).await {
            Ok(_) | Err(TenantError::NotFound) => {}
            Err(error) => return Err(error.into()),
        }
        kind
    };
    check(write.transaction()).await?;
    if let Some(caller) = caller {
        write
            .allow_tenant_deletion(caller, tenant_id)
            .await?
            .map_err(TenantError::from)?;
    }
    confirm(write.transaction()).await?;
    if let Some(tenant) = stored_id(tenant_id) {
        end_tenant_credentials(
            &state.library,
            write.transaction(),
            (tenant, None),
            CliTenantEnding::Erase,
            AgentTenantEnding::Purge,
        )
        .await?;
    }
    Ok(delete_tenant(write, caller, tenant_id, kind, &state.erasure).await?)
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct LockedTenantCredentials {
    token_rows: Vec<personal_token::Model>,
    pub(super) agent_rows: Vec<agent_sign_in::Model>,
    pub(super) person_rows: Vec<person_sign_in::Model>,
}

pub(super) async fn lock_tenant_credentials(
    transaction: &DatabaseTransaction,
    (tenant_id, account_id): (Uuid, Option<Uuid>),
    cli_ending: CliTenantEnding,
) -> Result<LockedTenantCredentials, DbErr> {
    let agent_rows = AgentSignInRepository::builder()
        .connection(transaction)
        .build()
        .lock_in_tenant_for_update(tenant_id, account_id)
        .await?;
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
    let token_rows = PersonalTokenRepository::builder()
        .connection(transaction)
        .build()
        .lock_tenant(tenant_id, account_id)
        .await?;
    Ok(LockedTenantCredentials::builder()
        .token_rows(token_rows)
        .agent_rows(agent_rows)
        .person_rows(person_rows)
        .build())
}

pub(super) async fn end_locked_tenant_credentials(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    scope: (Uuid, Option<Uuid>),
    locked: LockedTenantCredentials,
    (cli_ending, agent_ending): (CliTenantEnding, AgentTenantEnding),
) -> Result<(), DbErr> {
    let (tenant_id, account_id) = scope;
    let agent_ids = locked
        .agent_rows
        .iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    let person_ids = locked
        .person_rows
        .into_iter()
        .map(|row| row.id)
        .collect::<Vec<_>>();
    if let AgentTenantEnding::Retain(ending) = &agent_ending {
        end_scoped_agent_connections(library, transaction, &locked.agent_rows, ending).await?;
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
            PersonalTokenRepository::builder()
                .connection(transaction)
                .build()
                .delete_ids(&locked.token_rows.iter().map(|r| r.id).collect::<Vec<_>>())
                .await?;
        }
        CliTenantEnding::Retain { now, reason } => {
            end_person_sign_ins(transaction, &person_ids, now, reason).await?;
            stop_live_tenant_tokens(library, transaction, tenant_id, locked.token_rows, now)
                .await?;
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

async fn stop_live_tenant_tokens(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    token_rows: Vec<personal_token::Model>,
    now: i64,
) -> Result<(), DbErr> {
    let live_tokens: Vec<_> = token_rows
        .into_iter()
        .filter(|row| row.ended_at.is_none() && row.expires_at.timestamp_millis() > now)
        .collect();
    if live_tokens.is_empty() {
        return Ok(());
    }
    let namespace = tenants_by_id(transaction, &[tenant_id.to_string()])
        .await
        .map_err(|e| DbErr::Custom(e.to_string()))?
        .remove(&tenant_id.to_string())
        .ok_or_else(|| DbErr::RecordNotFound("Token namespace was not found".into()))?;
    let line = format!("you left {}", namespace.name);
    personal_token_lifecycle::stop(
        library.events(),
        transaction,
        live_tokens,
        ("left_org", &line, "left_org"),
        now,
    )
    .await
}

pub(super) async fn end_tenant_credentials(
    library: &lorebay_core::LibraryState,
    transaction: &DatabaseTransaction,
    scope: (Uuid, Option<Uuid>),
    cli_ending: CliTenantEnding,
    agent_ending: AgentTenantEnding,
) -> Result<(), DbErr> {
    let locked = lock_tenant_credentials(transaction, scope, cli_ending).await?;
    end_locked_tenant_credentials(
        library,
        transaction,
        scope,
        locked,
        (cli_ending, agent_ending),
    )
    .await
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
            crate::repository::hand_off::HandOffRepository::builder()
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

async fn deletion_counts(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    tenant_id: &str,
) -> Result<DeletionCounts, TenantDeletionError> {
    let content = tenant_content_counts_in(transaction, tenant_id).await?;
    let tenant = stored_id(tenant_id).ok_or(TenantError::NotFound)?;
    let members = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .active_members(tenant)
        .await?;
    let people = members.iter().filter(|member| !member.deleting).count();
    let agents = AgentRepository::builder()
        .connection(transaction)
        .build()
        .count_live_in_tenant(
            tenant,
            unix_millis(state.clock.now()).map_err(anyhow::Error::from)?,
        )
        .await?;
    Ok(DeletionCounts {
        spaces: content.spaces,
        goals: content.goals,
        tasks: content.tasks,
        knowledge_entries: content.knowledge_entries,
        files: content.files,
        people: u64::try_from(people).map_err(anyhow::Error::from)?,
        agents,
    })
}

async fn lock_deleting_caller(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), TenantDeletionError> {
    let account = caller
        .account_id
        .as_deref()
        .and_then(stored_id)
        .ok_or(TenantError::NotFound)?;
    AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_key_share(account)
        .await?
        .ok_or(TenantError::NotFound)?;
    let tenant = lock_tenant_for_deletion(transaction, &caller.tenant_id).await?;
    require_live_tenant(transaction, &tenant.id).await?;
    let id = stored_id(&tenant.id).ok_or(TenantError::NotFound)?;
    AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_share(account, id)
        .await?;
    let held = held_caller(transaction, caller).await?;
    require_org(transaction, &tenant.id, tenant.name).await?;
    if held.org_role != caller.org_role {
        state
            .library
            .allow_write_caller_policy(transaction, &held, WriteOperation::DeleteTenant)
            .await?
            .map_err(TenantError::from)?;
    }
    Ok(())
}

async fn held_caller(
    transaction: &DatabaseTransaction,
    caller: &Caller,
) -> Result<Caller, TenantDeletionError> {
    let account = caller
        .account_id
        .as_deref()
        .and_then(stored_id)
        .ok_or(TenantError::NotFound)?;
    refuse_inactive_account(transaction, account)
        .await
        .map_err(deletion_access_error)?;
    let (_, org_role) =
        linked_caller_person(transaction, account, &caller.tenant_id, caller.tenant_kind)
            .await
            .map_err(deletion_access_error)?
            .filter(|(person, _)| person.id == caller.person_id)
            .ok_or(TenantError::NotFound)?;
    Ok(Caller {
        org_role,
        ..caller.clone()
    })
}

fn deletion_access_error(error: AccessError) -> TenantDeletionError {
    match error {
        AccessError::AccountDeleted => TenantError::Caller(CallerError::AccountDeleted).into(),
        AccessError::AccountStopped => TenantError::Caller(CallerError::AccountStopped).into(),
        AccessError::Tenant(error) => error.into(),
        other => TenantDeletionError::Unavailable(other.into()),
    }
}

async fn require_org(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    name: String,
) -> Result<(), TenantDeletionError> {
    if tenant_kind(transaction, tenant_id).await? == TenantKind::Personal {
        return Err(TenantError::PersonalNamespaceDeletion { name }.into());
    }
    Ok(())
}
