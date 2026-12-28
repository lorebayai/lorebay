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
use crate::entity::{
    space_layout as layout, space_setup_card_dismiss as dismissal, space_setup_card_hide as hide,
};

/// Registers the purge of the layouts and Get started rows of a deleted or erased namespace or
/// space, and of a deleted account's Hides.
pub fn space_layout_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ErasureCause::Deletion, ErasureCause::Erasure]
        .into_iter()
        .flat_map(|cause| [ScopeKind::Tenant, ScopeKind::Space].map(|kind| (kind, cause)))
        .chain([(ScopeKind::Account, ErasureCause::Deletion)])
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
            let remove = |step, limit| async move {
                let delete = rows(self.0, (step, id), limit)?;
                let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                Ok(deleted.rows_affected())
            };
            let steps = if self.0 == ScopeKind::Account { 1 } else { 3 };
            let last_key =
                remove_next_batch(request.from, steps, request.row_ceiling(), remove).await?;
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
        // Step 0 stays the layout, so that a purge stopped part way resumes where it was.
        (ScopeKind::Tenant, 0) => {
            delete_batch(layout::Entity, layout::Column::TenantId.eq(id), limit)
        }
        (ScopeKind::Tenant, 1) => delete_batch(hide::Entity, hide::Column::TenantId.eq(id), limit),
        (ScopeKind::Tenant, 2) => {
            delete_batch(dismissal::Entity, dismissal::Column::TenantId.eq(id), limit)
        }
        (ScopeKind::Space, 0) => {
            delete_batch(layout::Entity, layout::Column::SpaceId.eq(id), limit)
        }
        (ScopeKind::Space, 1) => delete_batch(hide::Entity, hide::Column::SpaceId.eq(id), limit),
        (ScopeKind::Space, 2) => {
            delete_batch(dismissal::Entity, dismissal::Column::SpaceId.eq(id), limit)
        }
        (ScopeKind::Account, 0) => {
            delete_batch(hide::Entity, hide::Column::AccountId.eq(id), limit)
        }
        _ => return Err(StorageError::Corrupt),
    })
}
