use std::collections::BTreeMap;

use lorebay_core::{LibraryState, TenantError, WriteOperation, WriteScope};
use lorebay_database::Database;
use lorebay_types::{Clock, unix_millis};
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use uuid::Uuid;

use super::access::{AccessError, active_linked_person, lock_account_link};
use super::account::scoped_record;
use super::agent_ending::{AgentEnding, end_connections};
use super::agent_notices::append_connection_notice;
use super::credential_cleanup::CredentialCleanupError;
use super::stored::{stored_time, wire_time};
use crate::AgentSignInTimers;
use crate::entity::agent_sign_in;
use crate::repository::agent_sign_in::AgentSignInRepository;

const BATCH: u64 = 100;

pub(super) async fn clean_agent_connections(
    database: &Database,
    library: &LibraryState,
    clock: &dyn Clock,
    timers: &AgentSignInTimers,
) -> Result<u64, CredentialCleanupError> {
    let mut after = None;
    let mut ended = 0;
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
            .lifecycle_page(unused, disconnect, after, BATCH)
            .await?;
        let full = rows.len() as u64 == BATCH;
        after = rows.last().map(|row| row.id);
        let mut owners = BTreeMap::<(Uuid, Uuid), Vec<Uuid>>::new();
        for row in rows {
            owners
                .entry((row.account_id, row.tenant_id))
                .or_default()
                .push(row.id);
        }
        for (owner, ids) in owners {
            // Every owner starts a fresh transaction before the account-to-parent lock chain.
            ended += clean_owner(database, library, clock, (timers, owner, &ids)).await?;
        }
        if !full {
            return Ok(ended);
        }
    }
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
    let last = wire_time(row.last_used_at.unwrap_or(row.created_at));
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
        append_connection_notice(
            library,
            transaction,
            row,
            &AgentEnding::new(now, "unused_marked", None),
        )
        .await
        .map_err(anyhow::Error::from)?;
        return Ok(Some(WriteOperation::MarkUnusedAgentSignIn));
    }
    Ok(None)
}
