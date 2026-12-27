use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_core::{
    delete_batch, delete_scope_agent_deliveries, purge_row_batches, require_deletion,
};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::{DeleteStatement, SelectStatement};
use sea_orm::{
    ColumnTrait, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter, QuerySelect,
    QueryTrait,
};
use serde_json::Value;
use uuid::Uuid;

use crate::entity::{
    agent, agent_session, agent_sign_in, agent_sign_in_agent as sign_in_link,
    device_sign_in_request as device_request, hand_off, oauth_code, person_sign_in, personal_token,
    refresh_token_history as history, setup_link, setup_link_confirm as confirm,
};
use crate::repository::account::AccountRepository;
use crate::repository::account_change::AccountChangeRepository;

/// Registers the removal of a deleted tenant's sign-in rows, and the wait for accounts that name it.
pub fn tenant_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(TenantSignInRows), Arc::new(TenantAccounts)]
}

const SIGN_IN_STEPS: usize = 14;

struct TenantSignInRows;

impl PurgeFunction for TenantSignInRows {
    fn name(&self) -> &'static str {
        "auth.tenant_rows"
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Tenant
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        purge_row_batches(
            tx,
            request,
            ScopeKind::Tenant,
            SIGN_IN_STEPS,
            move |step, limit| remove_sign_in_batch(tx, request.scope, step, limit),
        )
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }
}

struct TenantAccounts;

impl PurgeFunction for TenantAccounts {
    // Sorts after the content's functions, so a refusing account store never holds back content.
    fn name(&self) -> &'static str {
        "tenant.1_accounts"
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Tenant
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        wait_for_accounts(tx, request).boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }
}

// Normally the deletion removed these; a restored backup returns them beside the tombstone.
async fn remove_sign_in_batch(
    tx: &DatabaseTransaction,
    scope: &Scope,
    step: usize,
    limit: u64,
) -> Result<u64, StorageError> {
    if step == 1 {
        return delete_scope_agent_deliveries(tx, scope, limit).await;
    }
    let delete = sign_in_delete_statement(scope.id, step, limit).ok_or(StorageError::Corrupt)?;
    let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
    Ok(deleted.rows_affected())
}

fn sign_in_delete_statement(id: Uuid, step: usize, limit: u64) -> Option<DeleteStatement> {
    // The purge cursor persists these step numbers across restarts.
    Some(match step {
        0 => delete_batch(
            agent_session::Entity,
            agent_session::Column::TenantId.eq(id),
            limit,
        ),
        2 => delete_batch(
            sign_in_link::Entity,
            sign_in_link::Column::TenantId.eq(id),
            limit,
        ),
        3 => delete_batch(hand_off::Entity, hand_off::Column::TenantId.eq(id), limit),
        4 => delete_batch(
            oauth_code::Entity,
            oauth_code::Column::TenantId.eq(id),
            limit,
        ),
        5 => delete_batch(
            device_request::Entity,
            device_request::Column::TenantId.eq(id),
            limit,
        ),
        // The table has no tenant column and also holds browser sessions' history.
        // One step per sign-in kind: Postgres scans the whole table for an `OR` of subqueries.
        6 => delete_batch(
            history::Entity,
            history::Column::AgentSignInId.in_subquery(agent_sign_in_ids(id)),
            limit,
        ),
        7 => delete_batch(
            history::Entity,
            history::Column::PersonSignInId.in_subquery(person_sign_in_ids(id)),
            limit,
        ),
        8 => delete_batch(
            person_sign_in::Entity,
            person_sign_in::Column::TenantId.eq(id),
            limit,
        ),
        9 => delete_batch(
            agent_sign_in::Entity,
            agent_sign_in::Column::TenantId.eq(id),
            limit,
        ),
        10 => delete_batch(agent::Entity, agent::Column::TenantId.eq(id), limit),
        11 => delete_batch(confirm::Entity, confirm::Column::TenantId.eq(id), limit),
        12 => delete_batch(
            setup_link::Entity,
            setup_link::Column::TenantId.eq(id),
            limit,
        ),
        13 => delete_batch(
            personal_token::Entity,
            personal_token::Column::TenantId.eq(id),
            limit,
        ),
        _ => return None,
    })
}

fn agent_sign_in_ids(tenant: Uuid) -> SelectStatement {
    agent_sign_in::Entity::find()
        .select_only()
        .column(agent_sign_in::Column::Id)
        .filter(agent_sign_in::Column::TenantId.eq(tenant))
        .into_query()
}

fn person_sign_in_ids(tenant: Uuid) -> SelectStatement {
    person_sign_in::Entity::find()
        .select_only()
        .column(person_sign_in::Column::Id)
        .filter(person_sign_in::Column::TenantId.eq(tenant))
        .into_query()
}

async fn wait_for_accounts(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
) -> Result<PurgeStep, StorageError> {
    if request.scope.kind != ScopeKind::Tenant || request.to.is_some() {
        return Err(StorageError::Corrupt);
    }
    require_deletion(tx, request.scope).await?;
    let accounts = AccountRepository::builder().connection(tx).build();
    let changes = AccountChangeRepository::builder().connection(tx).build();
    let tenant = request.scope.id;
    let named = accounts
        .by_namespace(tenant)
        .await
        .map_err(anyhow::Error::from)?
        .is_some()
        || changes
            .by_finished_tenant(tenant)
            .await
            .map_err(anyhow::Error::from)?
            .is_some();
    // Without a cursor the step counts as blocked, and the job tries it again next round.
    Ok(PurgeStep {
        done: !named,
        last_key: None,
    })
}
