use std::future::ready;
use std::slice::from_ref;

use anyhow::{Context, Result};
use futures_util::stream::{self, StreamExt};
use lorebay_core::{
    OperationWriteRecord, PersonDetails, Tenant, TenantError, change_person, leave_person,
    lock_tenant_for_person_change, lock_tenant_for_rename, person_by_id, release_tenant_slug,
    tenants_by_id, unjournaled_person_personal_context_erasures,
};
use lorebay_jobs::JobContext;
use lorebay_types::now_millis;
use sea_orm::{ActiveEnum as _, ConnectionTrait, DatabaseExecutor, DatabaseTransaction};
use serde_json::json;
use tokio::time::sleep;
use uuid::Uuid;

use super::account_deletion::run_deletion_step;
use super::agent_ending::AgentEnding;
use super::operator::OPERATOR_ACT_METADATA_KEY;
use super::stored::{require_stored_id, stored_time};
use super::tenant_deletion::{AgentTenantEnding, CliTenantEnding, end_tenant_credentials};
use super::write::{PreparedWrite, finish_optional_write};
use crate::AuthState;
use crate::entity::{account, account_change, account_person};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::{AccountChangeKind, AccountChangeRepository};
use crate::repository::account_person::AccountPersonRepository;

pub(crate) async fn run_job(context: &JobContext) -> Result<()> {
    let state = crate::state(context.parts())?;
    loop {
        if context.is_stopping() {
            return Ok(());
        }
        // Any permit queued before this pass starts is already covered by `open_oldest_first`.
        tokio::select! {
            biased;
            () = state.identity.account_changes.notified() => {}
            () = ready(()) => {}
        }
        run_pass(context, &state).await;
        tokio::select! {
            biased;
            () = context.stopped() => return Ok(()),
            () = state.identity.account_changes.notified() => {}
            () = sleep(state.settings.account_changes) => {}
        }
    }
}

pub(crate) async fn read_personal_slug(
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
        .for_each_concurrent(
            state.settings.account_changes_at_once,
            |change| async move {
                if let Err(error) = process_change(context, state, change.id).await {
                    tracing::error!(%error, change_id = %change.id, "account change failed");
                }
            },
        )
        .await;
}

async fn process_change(context: &JobContext, state: &AuthState, change_id: Uuid) -> Result<()> {
    loop {
        if context.is_stopping() {
            return Ok(());
        }
        let Some(change) = AccountChangeRepository::builder()
            .connection(state.database.connection())
            .build()
            .by_id(change_id)
            .await?
        else {
            return Ok(());
        };
        if change.kind == AccountChangeKind::Deletion.to_value() {
            if run_deletion_step(context, state, change).await? {
                return Ok(());
            }
            continue;
        }
        match next_candidate_for(state.database.connection(), &change, None).await? {
            Some(link) => {
                context
                    .step(write_tenant(
                        state,
                        &change,
                        &link,
                        AccountChangeKind::Profile,
                    ))
                    .await?;
            }
            None => {
                if context.step(delete_finished_change(state, &change)).await? {
                    return Ok(());
                }
            }
        }
    }
}

pub(super) async fn next_candidate_for<'a, C>(
    connection: &'a C,
    change: &account_change::Model,
    excluded_tenant: Option<Uuid>,
) -> Result<Option<account_person::Model>>
where
    C: ConnectionTrait,
    &'a C: Into<DatabaseExecutor<'a>>,
{
    let mut links = AccountPersonRepository::builder()
        .connection(connection)
        .build()
        .by_account(change.account_id)
        .await?;
    if let Some(excluded) = excluded_tenant {
        links.retain(|link| link.tenant_id != excluded);
    }
    if let Some(finished) = change.finished_tenant_id {
        links.retain(|link| link.tenant_id > finished);
    }
    links.sort_by_key(|link| link.tenant_id);
    let kind = AccountChangeKind::try_from_value(&change.kind)?;
    for link in links {
        if candidate_pending(connection, &link, kind).await? {
            return Ok(Some(link));
        }
    }
    Ok(None)
}

async fn candidate_pending<'a, C>(
    connection: &'a C,
    link: &account_person::Model,
    kind: AccountChangeKind,
) -> Result<bool>
where
    C: ConnectionTrait,
    &'a C: Into<DatabaseExecutor<'a>>,
{
    let tenant_id = link.tenant_id.to_string();
    let person_id = link.person_id.to_string();
    // Each tenant checks its own live-tenant gate; no bulk read spans tenants.
    match person_by_id(connection, &tenant_id, &person_id).await {
        Ok(Some(person)) if person.removed_at.is_none() => Ok(true),
        Ok(Some(_)) if kind == AccountChangeKind::Deletion => {
            Ok(!unjournaled_person_personal_context_erasures(
                connection,
                link.tenant_id,
                link.person_id,
            )
            .await?
            .is_empty())
        }
        Ok(Some(_) | None) | Err(TenantError::NotFound) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

async fn delete_finished_change(state: &AuthState, change: &account_change::Model) -> Result<bool> {
    let transaction = state.database.begin_write().await?;
    let prepared = finish_profile_change(&transaction, change).await;
    Ok(finish_optional_write(
        &state.library,
        transaction,
        prepared,
        "account change deletion",
    )
    .await?
    .is_some())
}

async fn finish_profile_change(
    transaction: &DatabaseTransaction,
    expected: &account_change::Model,
) -> Result<Option<PreparedWrite<()>>> {
    let Some(account) = AccountRepository::builder()
        .connection(transaction)
        .build()
        .lock_for_no_key_update(expected.account_id)
        .await?
    else {
        return Ok(None);
    };
    let personal =
        lock_tenant_for_rename(transaction, &account.namespace_tenant_id.to_string()).await?;
    let changes = AccountChangeRepository::builder()
        .connection(transaction)
        .build();
    let Some(current) = changes.lock_for_update(expected.id).await? else {
        return Ok(None);
    };
    if current.revision != expected.revision
        || current.finished_tenant_id != expected.finished_tenant_id
        || current.kind != AccountChangeKind::Profile.to_value()
        || next_candidate_for(transaction, &current, None)
            .await?
            .is_some()
    {
        return Ok(None);
    }
    if let Some(slug) = &current.release_slug {
        release_tenant_slug(transaction, &personal, slug).await?;
    }
    anyhow::ensure!(
        changes
            .delete_if_revision(current.id, current.revision)
            .await?
            == 1,
        "profile completion lost its locked revision"
    );
    Ok(Some(PreparedWrite::empty(())))
}

pub(super) async fn write_tenant(
    state: &AuthState,
    change: &account_change::Model,
    link: &account_person::Model,
    kind: AccountChangeKind,
) -> Result<()> {
    let transaction = state.database.begin_write().await?;
    let result = apply_tenant_change(state, &transaction, change, link, kind).await;
    let Some(needs_progress) =
        finish_optional_write(&state.library, transaction, result, "account change tenant").await?
    else {
        return Ok(());
    };
    if needs_progress {
        save_deletion_progress(state, change.id, change.revision, link.tenant_id).await?;
    }
    Ok(())
}

async fn apply_tenant_change(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    change: &account_change::Model,
    link: &account_person::Model,
    kind: AccountChangeKind,
) -> Result<Option<PreparedWrite<bool>>> {
    let Some((account, tenant, locked_link)) =
        lock_tenant_change_targets(transaction, change, link, kind).await?
    else {
        return Ok(None);
    };
    let tenant_id = link.tenant_id.to_string();
    let outcome = run_tenant_write(
        state,
        transaction,
        (&account, tenant),
        (&tenant_id, locked_link.person_id),
        (kind, change.operator_act_id),
    )
    .await?;
    if kind == AccountChangeKind::Deletion && !outcome.erasure_records.is_empty() {
        return Ok(Some(outcome.with_value(true)));
    }
    let now = stored_time(now_millis()?)?;
    AccountChangeRepository::builder()
        .connection(transaction)
        .build()
        .save_progress(change.id, change.revision, link.tenant_id, now)
        .await?;
    Ok(Some(outcome.with_value(false)))
}

async fn lock_tenant_change_targets(
    transaction: &DatabaseTransaction,
    change: &account_change::Model,
    link: &account_person::Model,
    kind: AccountChangeKind,
) -> Result<Option<(account::Model, Tenant, account_person::Model)>> {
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
    let links = AccountPersonRepository::builder()
        .connection(transaction)
        .build();
    let locked_link = match kind {
        AccountChangeKind::Deletion => {
            links
                .lock_for_removal(change.account_id, link.tenant_id)
                .await?
        }
        AccountChangeKind::Profile => links.lock_share(change.account_id, link.tenant_id).await?,
    };
    let Some(locked_link) = locked_link else {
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
        || locked_change.kind != kind.to_value()
    {
        return Ok(None);
    }
    Ok(Some((account, tenant, locked_link)))
}

async fn save_deletion_progress(
    state: &AuthState,
    change_id: Uuid,
    revision: i64,
    tenant_id: Uuid,
) -> Result<()> {
    let transaction = state.database.begin_write().await?;
    let result = async {
        let changes = AccountChangeRepository::builder()
            .connection(&transaction)
            .build();
        let Some(locked) = changes.lock_for_update(change_id).await? else {
            return Ok::<_, anyhow::Error>(None);
        };
        if locked.revision != revision || locked.kind != AccountChangeKind::Deletion.to_value() {
            return Ok(None);
        }
        let now = stored_time(now_millis()?)?;
        let updated = changes
            .save_progress(change_id, revision, tenant_id, now)
            .await?;
        Ok((updated > 0).then(|| PreparedWrite::empty(())))
    }
    .await;
    finish_optional_write(
        &state.library,
        transaction,
        result,
        "account deletion tenant progress",
    )
    .await?;
    Ok(())
}

async fn run_tenant_write(
    state: &AuthState,
    transaction: &DatabaseTransaction,
    (account, locked_tenant): (&account::Model, Tenant),
    (tenant_id, person_id): (&str, Uuid),
    (kind, operator_act_id): (AccountChangeKind, Option<Uuid>),
) -> Result<PreparedWrite<()>> {
    let details = match kind {
        AccountChangeKind::Profile => {
            let personal_slug = personal_slug(transaction, account, locked_tenant).await?;
            Some(PersonDetails::new(personal_slug, account.name.clone())?)
        }
        AccountChangeKind::Deletion => None,
    };
    let person_id_str = person_id.to_string();
    let outcome = state
        .library
        .run_write_in_transaction(transaction, async |write| {
            if let Some(details) = details {
                change_person(write, tenant_id, &person_id_str, details).await?;
            } else {
                let tenant_uuid = require_stored_id(tenant_id)?;
                let actor = operator_act_id.is_none().then_some(person_id);
                let ending = AgentEnding::new(
                    lorebay_types::unix_millis(state.clock.now())?,
                    "account_deleted",
                    actor,
                )
                .with_operator_act(operator_act_id);
                end_tenant_credentials(
                    &state.library,
                    write.transaction(),
                    (tenant_uuid, Some(account.id)),
                    CliTenantEnding::Erase,
                    AgentTenantEnding::Retain(ending),
                )
                .await?;
                leave_person(write, tenant_id, &person_id_str).await?;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await?;
    let mut prepared = PreparedWrite::from(outcome);
    if let Some(act_id) = operator_act_id {
        stamp_operator_act(&mut prepared.records, act_id);
    }
    Ok(prepared)
}

pub(super) fn stamp_operator_act(records: &mut [OperationWriteRecord], act_id: Uuid) {
    let value = json!(act_id);
    for record in records {
        record
            .metadata
            .insert(OPERATOR_ACT_METADATA_KEY.into(), value.clone());
        for transition in &mut record.work_transitions {
            transition
                .metadata
                .insert(OPERATOR_ACT_METADATA_KEY.into(), value.clone());
        }
    }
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
