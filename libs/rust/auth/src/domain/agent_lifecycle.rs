use std::collections::BTreeMap;

use lorebay_core::{LibraryState, TenantError, WriteOperation, WriteScope};
use lorebay_database::Database;
use lorebay_types::{Clock, unix_millis};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use uuid::Uuid;

use super::access::{
    AccessError, AgentTenantLock, active_linked_person, lock_account_link, lock_agent_graph,
};
use super::account::scoped_record;
use super::agent_ending::{AgentEnding, end_connections};
use super::agent_notices::{append_connection_notice, append_unused_notice};
use super::agents::last_use;
use super::credential_cleanup::CredentialCleanupError;
use super::stored::stored_time;
use crate::AgentSignInTimers;
use crate::entity::agent_sign_in;
use crate::repository::agent_sign_in::AgentSignInRepository;
use crate::repository::agent_sign_in_agent::AgentSignInAgentRepository;

pub(super) async fn clean_agent_connections(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    timers: &AgentSignInTimers,
    limit: u64,
) -> Result<u64, CredentialCleanupError> {
    let mut after = None;
    let mut ended = remove_lapsed_runs(database, library, clock, limit).await?;
    loop {
        let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
        let unused = now
            .saturating_sub(i64::try_from(timers.unused.as_millis()).map_err(anyhow::Error::from)?);
        let disconnect = now.saturating_sub(
            i64::try_from(timers.disconnect.as_millis()).map_err(anyhow::Error::from)?,
        );
        let rows = AgentSignInRepository::builder()
            .connection(database.connection())
            .build()
            .lifecycle_page(unused, disconnect, after, limit)
            .await?;
        let full = rows.len() as u64 == limit;
        after = rows.last().map(|row| row.id);
        for (owner, ids) in by_owner(rows) {
            // Every owner starts a fresh transaction before the account-to-parent lock chain.
            ended += clean_owner(database, library, clock, (timers, owner, &ids)).await?;
        }
        if !full {
            return Ok(ended);
        }
    }
}

fn by_owner(rows: Vec<agent_sign_in::Model>) -> BTreeMap<(Uuid, Uuid), Vec<Uuid>> {
    let mut owners = BTreeMap::<_, Vec<_>>::new();
    for row in rows {
        owners
            .entry((row.account_id, row.tenant_id))
            .or_default()
            .push(row.id);
    }
    owners
}

/// Removes runs whose code lapsed before anything exchanged it.
async fn remove_lapsed_runs(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    limit: u64,
) -> Result<u64, CredentialCleanupError> {
    let mut after = None;
    let mut removed = 0;
    loop {
        let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
        let rows = AgentSignInRepository::builder()
            .connection(database.connection())
            .build()
            .lapsed_code_page(now, after, limit)
            .await?;
        let full = rows.len() as u64 == limit;
        after = rows.last().map(|row| row.id);
        for (owner, ids) in by_owner(rows) {
            removed += remove_lapsed_owner(database, library, clock, (owner, &ids)).await?;
        }
        if !full {
            return Ok(removed);
        }
    }
}

/// Deletes under the exchange's locks, so a run is never deleted as it gets its credential.
async fn remove_lapsed_owner(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    ((account, tenant), ids): ((Uuid, Uuid), &[Uuid]),
) -> Result<u64, CredentialCleanupError> {
    let transaction = database.begin_write().await?;
    let scope = tenant.to_string();
    let write = AgentTenantLock::Write;
    match lock_agent_graph(&transaction, account, &scope, write).await {
        Ok(_) => {}
        Err(
            AccessError::AccountDeleted
            | AccessError::AccountStopped
            | AccessError::Unauthorized
            | AccessError::Tenant(TenantError::NotFound),
        ) => return Ok(0),
        Err(error) => return Err(anyhow::Error::from(error).into()),
    }
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    let repository = AgentSignInRepository::builder()
        .connection(&transaction)
        .build();
    let lapsed = repository.lock_lapsed_codes(ids, now).await?;
    if lapsed.is_empty() {
        return Ok(0);
    }
    AgentSignInAgentRepository::builder()
        .connection(&transaction)
        .build()
        .delete_by_sign_in_ids(tenant, &lapsed)
        .await?;
    let removed = repository.delete_by_ids(&lapsed).await?;
    let records = lapsed
        .into_iter()
        .map(|id| {
            scoped_record(
                WriteOperation::DeleteExpiredSignIns,
                WriteScope::Tenant(scope.clone()),
                "agent_sign_in",
                id,
            )
        })
        .collect::<Vec<_>>();
    library.finish_write(transaction, &records, None).await?;
    Ok(removed)
}

async fn clean_owner(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    input: (&AgentSignInTimers, (Uuid, Uuid), &[Uuid]),
) -> Result<u64, CredentialCleanupError> {
    let (timers, (account, tenant), ids) = input;
    let transaction = database.begin_write().await?;
    let link = match lock_account_link(&transaction, account, &tenant.to_string()).await {
        Ok(link) => link,
        Err(
            AccessError::AccountDeleted
            | AccessError::AccountStopped
            | AccessError::Unauthorized
            | AccessError::Tenant(TenantError::NotFound),
        ) => return Ok(0),
        Err(error) => return Err(anyhow::Error::from(error).into()),
    };
    if active_linked_person(&transaction, &tenant.to_string(), link)
        .await
        .map_err(anyhow::Error::from)?
        .is_none()
    {
        return Ok(0);
    }
    let rows = AgentSignInRepository::builder()
        .connection(&transaction)
        .build()
        .lock_owner_rows(account, tenant, ids)
        .await?;
    let now = unix_millis(clock.now()).map_err(anyhow::Error::from)?;
    let mut records = Vec::new();
    let mut ended = 0;
    for row in rows {
        let action = clean_locked(library, &transaction, &row, (timers, now)).await?;
        if let Some(operation) = action {
            ended += u64::from(operation == WriteOperation::DeleteExpiredSignIns);
            records.push(scoped_record(
                operation,
                WriteScope::Tenant(tenant.to_string()),
                "agent_sign_in",
                row.id,
            ));
        }
    }
    library.finish_write(transaction, &records, None).await?;
    Ok(ended)
}

async fn clean_locked(
    library: &LibraryState,
    transaction: &DatabaseTransaction,
    row: &agent_sign_in::Model,
    input: (&AgentSignInTimers, i64),
) -> Result<Option<WriteOperation>, CredentialCleanupError> {
    let (timers, now) = input;
    if row.ended_at.is_some() {
        return Ok(None);
    }
    let last = last_use(row);
    if now >= timers.deadline(last)? {
        let ending = AgentEnding::new(now, "unused", None);
        if end_connections(transaction, &[row.id], ending.clone()).await? > 0 {
            append_connection_notice(library, transaction, row, &ending)
                .await
                .map_err(anyhow::Error::from)?;
            return Ok(Some(WriteOperation::DeleteExpiredSignIns));
        }
    } else if row.unused_notified_at.is_none()
        && now.saturating_sub(last)
            >= i64::try_from(timers.unused.as_millis()).map_err(anyhow::Error::from)?
    {
        let mut model = row.clone().into_active_model();
        model.unused_notified_at = Set(Some(stored_time(now)?));
        AgentSignInRepository::builder()
            .connection(transaction)
            .build()
            .update(model)
            .await?;
        append_unused_notice(library, transaction, row, now, timers.deadline(last)?)
            .await
            .map_err(anyhow::Error::from)?;
        return Ok(Some(WriteOperation::MarkUnusedAgentSignIn));
    }
    Ok(None)
}
