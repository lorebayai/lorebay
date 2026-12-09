use std::slice::from_ref;
use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::stream::{self, StreamExt};
use lorebay_core::{
    PersonDetails, Tenant, TenantError, change_person, lock_tenant_for_person_change, person_by_id,
    tenants_by_id,
};
use lorebay_jobs::JobContext;
use lorebay_types::now_millis;
use sea_orm::{DatabaseConnection, DatabaseTransaction};
use tokio::time::sleep;
use uuid::Uuid;

use super::stored::stored_time;
use super::write::{PreparedWrite, finish_optional_write};
use crate::AuthState;
use crate::entity::{account, account_change, account_person};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;
use crate::repository::account_person::AccountPersonRepository;

const PASS_CONCURRENCY: usize = 8;
const POLL_INTERVAL: Duration = Duration::from_secs(30);

pub(crate) async fn run_job(context: &JobContext) -> Result<()> {
    let state = crate::state(context.parts())?;
    loop {
        if context.is_stopping() {
            return Ok(());
        }
        run_pass(context, &state).await;
        tokio::select! {
            biased;
            () = context.stopped() => return Ok(()),
            () = state.identity.account_changes.notified() => {}
            () = sleep(POLL_INTERVAL) => {}
        }
    }
}

pub(super) async fn read_personal_slug(
    transaction: &DatabaseTransaction,
    namespace_tenant_id: Uuid,
) -> Result<String> {
    let personal_id = namespace_tenant_id.to_string();
    Ok(tenants_by_id(transaction, from_ref(&personal_id))
        .await?
        .remove(&personal_id)
        .context("missing personal namespace")?
        .slug)
}

async fn run_pass(context: &JobContext, state: &AuthState) {
    let changes = match AccountChangeRepository::builder()
        .connection(state.database.connection())
        .build()
        .open_oldest_first()
        .await
    {
        Ok(changes) => changes,
        Err(error) => {
            tracing::error!(%error, "could not read open account changes");
            return;
        }
    };
    stream::iter(changes)
        .for_each_concurrent(PASS_CONCURRENCY, |change| async move {
            if let Err(error) = process_change(context, state, change.id).await {
                tracing::error!(%error, change_id = %change.id, "account change failed");
            }
        })
        .await;
}

async fn process_change(context: &JobContext, state: &AuthState, change_id: Uuid) -> Result<()> {
    loop {
        if context.is_stopping() {
            return Ok(());
        }
        let Some((change, candidate)) = next_candidate(state, change_id).await? else {
            return Ok(());
        };
        match candidate {
            Some(link) => context.step(write_tenant(state, &change, &link)).await?,
            None => {
                if context
                    .step(delete_finished_change(state, change.id, change.revision))
                    .await?
                {
                    return Ok(());
                }
            }
        }
    }
}

async fn next_candidate(
    state: &AuthState,
    change_id: Uuid,
) -> Result<Option<(account_change::Model, Option<account_person::Model>)>> {
    let connection = state.database.connection();
    let Some(change) = AccountChangeRepository::builder()
        .connection(connection)
        .build()
        .by_id(change_id)
        .await?
    else {
        return Ok(None);
    };
    let mut links = AccountPersonRepository::builder()
        .connection(connection)
        .build()
        .by_account(change.account_id)
        .await?;
    if let Some(finished) = change.finished_tenant_id {
        links.retain(|link| link.tenant_id > finished);
    }
    links.sort_by_key(|link| link.tenant_id);
    for link in links {
        if candidate_active(connection, &link).await? {
            return Ok(Some((change, Some(link))));
        }
    }
    Ok(Some((change, None)))
}

async fn candidate_active(
    connection: &DatabaseConnection,
    link: &account_person::Model,
) -> Result<bool> {
    let tenant_id = link.tenant_id.to_string();
    let person_id = link.person_id.to_string();
    // Each tenant checks its own live-tenant gate; no bulk read spans tenants.
    match person_by_id(connection, &tenant_id, &person_id).await {
        Ok(Some(person)) => Ok(person.removed_at.is_none()),
        Ok(None) | Err(TenantError::NotFound) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

async fn delete_finished_change(state: &AuthState, change_id: Uuid, revision: i64) -> Result<bool> {
    let transaction = state.database.begin_write().await?;
    let deleted = AccountChangeRepository::builder()
        .connection(&transaction)
        .build()
        .delete_if_revision(change_id, revision)
        .await;
    let prepared = deleted
        .map(|rows| (rows > 0).then(|| PreparedWrite::empty(())))
        .map_err(anyhow::Error::from);
    Ok(finish_optional_write(
        &state.library,
        transaction,
        prepared,
        "account change deletion",
    )
    .await?
    .is_some())
}

async fn write_tenant(
    state: &AuthState,
    change: &account_change::Model,
    link: &account_person::Model,
) -> Result<()> {
    let transaction = state.database.begin_write().await?;
    let result = apply_tenant_change(state, &transaction, change, link).await;
    finish_optional_write(&state.library, transaction, result, "account change tenant").await?;
    Ok(())
}

async fn apply_tenant_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    change: &account_change::Model,
    link: &account_person::Model,
) -> Result<Option<PreparedWrite<()>>> {
    let Some(account) = AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_key_share(change.account_id)
        .await?
    else {
        return Ok(None);
    };
    let tenant_id = link.tenant_id.to_string();
    let tenant = match lock_tenant_for_person_change(transaction, &tenant_id).await {
        Ok(tenant) => tenant,
        Err(TenantError::NotFound) => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let Some(locked_link) = AccountPersonRepository::builder()
        .connection(transaction)
        .build()
        .lock_share(change.account_id, link.tenant_id)
        .await?
    else {
        return Ok(None);
    };
    let Some(locked_change) = AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_update(change.id)
        .await?
    else {
        return Ok(None);
    };
    if locked_change.revision != change.revision
        || locked_change.finished_tenant_id != change.finished_tenant_id
    {
        return Ok(None);
    }
    let personal_slug = personal_slug(transaction, &account, tenant).await?;
    let details = PersonDetails::new(personal_slug, account.name)?;
    let outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            change_person(
                write,
                &tenant_id,
                &locked_link.person_id.to_string(),
                details,
            )
            .await?;
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    let now = stored_time(now_millis()?)?;
    AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .save_progress(change.id, change.revision, link.tenant_id, now)
        .await?;
    Ok(Some(PreparedWrite::from(outcome)))
}

async fn personal_slug(
    transaction: &DatabaseTransaction,
    account: &account::Model,
    locked_tenant: Tenant,
) -> Result<String> {
    if locked_tenant.id == account.namespace_tenant_id.to_string() {
        return Ok(locked_tenant.slug);
    }
    read_personal_slug(transaction, account.namespace_tenant_id).await
}
