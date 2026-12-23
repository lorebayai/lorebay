use std::sync::Arc;

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction};
use serde_json::Value;

use crate::domain::space_rows_purge::{delete_batch, remove_next_batch};
use crate::entity::space_search_name as name;

/// Registers name index purges for deletion and erasure.
pub fn search_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ErasureCause::Deletion, ErasureCause::Erasure]
        .into_iter()
        .flat_map(|cause| {
            use ScopeKind::{File, Record, Space, Tenant};
            [Tenant, Space, Record, File]
                .map(|kind| Arc::new(SearchPurge { kind, cause }) as Arc<dyn PurgeFunction>)
        })
        .collect()
}

struct SearchPurge {
    kind: ScopeKind,
    cause: ErasureCause,
}

impl PurgeFunction for SearchPurge {
    // Sorts before `core.space_rows` and `core.tenant_rows`, which delete the spaces the
    // rows point to.
    fn name(&self) -> &'static str {
        "core.search"
    }

    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }

    fn cause(&self) -> ErasureCause {
        self.cause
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
        async move {
            let column = match self.kind {
                ScopeKind::Tenant => name::Column::TenantId,
                ScopeKind::Space => name::Column::SpaceId,
                ScopeKind::Record | ScopeKind::File => name::Column::ObjectId,
                _ => return Err(StorageError::Corrupt),
            };
            let id = request.scope.id;
            let last_key = remove_next_batch(request.from, 1, |_, limit| async move {
                let delete = delete_batch(name::Entity, column.eq(id), limit);
                let removed = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                Ok(removed.rows_affected())
            })
            .await?;
            Ok(PurgeStep {
                done: last_key.is_none(),
                last_key,
            })
        }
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
