use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::{ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction};
use serde_json::Value;

use crate::domain::space_rows_purge::{delete_batch, remove_next_batch};
use crate::entity::space_layout as layout;

/// Registers the purge of the layouts of a deleted or erased namespace or space.
pub fn space_layout_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ErasureCause::Deletion, ErasureCause::Erasure]
        .into_iter()
        .flat_map(|cause| [ScopeKind::Tenant, ScopeKind::Space].map(|kind| (kind, cause)))
        .map(|(kind, cause)| Arc::new(LayoutPurge(kind, cause)) as Arc<dyn PurgeFunction>)
        .collect()
}

struct LayoutPurge(ScopeKind, ErasureCause);

impl PurgeFunction for LayoutPurge {
    // Sorts before the space and tenant row purges, which remove the rows these point at.
    fn name(&self) -> &'static str {
        "core.layouts"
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
            let remove = |_, limit| async move {
                let of_scope = match self.0 {
                    ScopeKind::Tenant => layout::Column::TenantId.eq(id),
                    _ => layout::Column::SpaceId.eq(id),
                };
                let delete = delete_batch(layout::Entity, Condition::all().add(of_scope), limit);
                let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                Ok(deleted.rows_affected())
            };
            let last_key = remove_next_batch(request.from, 1, remove).await?;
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
