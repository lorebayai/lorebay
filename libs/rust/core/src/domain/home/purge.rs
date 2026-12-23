use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::{DeleteStatement, Query, SelectStatement};
use sea_orm::{ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::space_rows_purge::{delete_batch, remove_next_batch};
use crate::entity::{
    home_open as open, home_pin as pin, home_state as home, home_widget as widget,
};

/// Registers the purge of Home rows naming a deleted or erased namespace, space, record or account.
pub fn home_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ErasureCause::Deletion, ErasureCause::Erasure]
        .into_iter()
        .flat_map(|cause| {
            [ScopeKind::Tenant, ScopeKind::Space, ScopeKind::Record].map(|kind| (kind, cause))
        })
        .chain([(ScopeKind::Account, ErasureCause::Deletion)])
        .map(|(kind, cause)| Arc::new(HomePurge(kind, cause)) as Arc<dyn PurgeFunction>)
        .collect()
}

struct HomePurge(ScopeKind, ErasureCause);

impl PurgeFunction for HomePurge {
    // Sorts before the space and tenant row purges, which remove rows these point at.
    fn name(&self) -> &'static str {
        "core.home"
    }

    fn scope_kind(&self) -> ScopeKind {
        self.0
    }

    fn cause(&self) -> ErasureCause {
        self.1
    }

    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        Box::pin(async move {
            if request.scope.kind != self.0 || request.to.is_some() {
                return Err(StorageError::Corrupt);
            }
            let (kind, id) = (request.scope.kind, request.scope.id);
            let steps = match kind {
                ScopeKind::Tenant | ScopeKind::Account => 4,
                ScopeKind::Space => 2,
                _ => 1,
            };
            let remove = |step, limit| async move {
                let delete = batch(kind, id, step, limit)?;
                let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                Ok(deleted.rows_affected())
            };
            let last_key = remove_next_batch(request.from, steps, remove).await?;
            Ok(PurgeStep {
                done: last_key.is_none(),
                last_key,
            })
        })
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        Box::pin(async { Ok(()) })
    }
}

fn homes(column: home::Column, account: Uuid) -> SelectStatement {
    Query::select()
        .column(column)
        .from(home::Entity)
        .cond_where(home::Column::AccountId.eq(account))
        .to_owned()
}

// The tenant lets the child indexes, which lead with it, serve an account's purge.
fn of_account(tenant: impl ColumnTrait, home: impl ColumnTrait, account: Uuid) -> Condition {
    Condition::all()
        .add(tenant.in_subquery(homes(home::Column::TenantId, account)))
        .add(home.in_subquery(homes(home::Column::Id, account)))
}

/// One batch of a scope's rows, children first; the purge cursor persists the step numbers.
fn batch(
    kind: ScopeKind,
    id: Uuid,
    step: usize,
    limit: u64,
) -> Result<DeleteStatement, StorageError> {
    Ok(match (kind, step) {
        (ScopeKind::Tenant, 0) => delete_batch(open::Entity, open::Column::TenantId.eq(id), limit),
        (ScopeKind::Tenant, 1) => delete_batch(pin::Entity, pin::Column::TenantId.eq(id), limit),
        (ScopeKind::Tenant, 2) => {
            delete_batch(widget::Entity, widget::Column::TenantId.eq(id), limit)
        }
        (ScopeKind::Tenant, 3) => delete_batch(home::Entity, home::Column::TenantId.eq(id), limit),
        (ScopeKind::Account, 0) => delete_batch(
            open::Entity,
            of_account(open::Column::TenantId, open::Column::HomeId, id),
            limit,
        ),
        (ScopeKind::Account, 1) => delete_batch(
            pin::Entity,
            of_account(pin::Column::TenantId, pin::Column::HomeId, id),
            limit,
        ),
        (ScopeKind::Account, 2) => delete_batch(
            widget::Entity,
            of_account(widget::Column::TenantId, widget::Column::HomeId, id),
            limit,
        ),
        (ScopeKind::Account, 3) => {
            delete_batch(home::Entity, home::Column::AccountId.eq(id), limit)
        }
        (ScopeKind::Space, 0) => delete_batch(pin::Entity, pin::Column::SpaceId.eq(id), limit),
        (ScopeKind::Space, 1) => {
            delete_batch(widget::Entity, widget::Column::FromSpace.eq(id), limit)
        }
        (ScopeKind::Record, 0) => delete_batch(pin::Entity, pin::Column::OuterId.eq(id), limit),
        _ => return Err(StorageError::Corrupt),
    })
}
