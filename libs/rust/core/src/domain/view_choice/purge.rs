use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::DeleteStatement;
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction};
use serde_json::Value;
use uuid::Uuid;

use crate::domain::space_rows_purge::{delete_batch, remove_next_batch};
use crate::entity::{space_connect_tool as connect_tool, space_view_choice as view_choice};

/// Registers the purge of view choices and last tools for a deleted or erased namespace, and a
/// deleted account.
pub fn view_choice_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [
        (ScopeKind::Tenant, ErasureCause::Deletion),
        (ScopeKind::Tenant, ErasureCause::Erasure),
        (ScopeKind::Account, ErasureCause::Deletion),
    ]
    .into_iter()
    .map(|(kind, cause)| Arc::new(ViewChoicePurge(kind, cause)) as Arc<dyn PurgeFunction>)
    .collect()
}

struct ViewChoicePurge(ScopeKind, ErasureCause);

impl PurgeFunction for ViewChoicePurge {
    // Sorts before the tenant row purge, which removes rows these point at.
    fn name(&self) -> &'static str {
        "core.choices"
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
            let id = request.scope.id;
            let remove = |step, limit| async move {
                let delete = rows(self.0, (step, id), limit)?;
                let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                Ok(deleted.rows_affected())
            };
            let last_key =
                remove_next_batch(request.from, 2, request.row_ceiling(), remove).await?;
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

fn rows(
    kind: ScopeKind,
    (step, id): (usize, Uuid),
    limit: u64,
) -> Result<DeleteStatement, StorageError> {
    Ok(match (kind, step) {
        (ScopeKind::Tenant, 0) => delete_batch(
            view_choice::Entity,
            view_choice::Column::TenantId.eq(id),
            limit,
        ),
        (ScopeKind::Account, 0) => delete_batch(
            view_choice::Entity,
            view_choice::Column::AccountId.eq(id),
            limit,
        ),
        (ScopeKind::Tenant, 1) => delete_batch(
            connect_tool::Entity,
            connect_tool::Column::TenantId.eq(id),
            limit,
        ),
        (ScopeKind::Account, 1) => delete_batch(
            connect_tool::Entity,
            connect_tool::Column::AccountId.eq(id),
            limit,
        ),
        _ => return Err(StorageError::Corrupt),
    })
}
