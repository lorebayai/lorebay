use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_core::{delete_space_agent_deliveries, purge_space_row_batches};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
    QueryTrait,
};
use serde_json::Value;
use uuid::Uuid;

use crate::entity::consent_hand_off::{Column, Entity};

/// Registers the removal of consent hand-offs and session deliveries for deleted spaces.
pub fn space_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(SpaceRowsPurge)]
}

const NAME: &str = "auth.space_rows";
const PURGE_STEPS: usize = 2;

struct SpaceRowsPurge;

impl PurgeFunction for SpaceRowsPurge {
    fn name(&self) -> &'static str {
        NAME
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Space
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
        Box::pin(async { Ok(Vec::new()) })
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        Box::pin(purge_space_row_batches(
            tx,
            request,
            PURGE_STEPS,
            move |step, limit| async move {
                let space = request.scope.id;
                match step {
                    0 => Ok(delete_hand_offs(tx, space, limit)
                        .await
                        .map_err(anyhow::Error::from)?),
                    _ => delete_space_agent_deliveries(tx, space, limit).await,
                }
            },
        ))
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        Box::pin(async { Ok(()) })
    }
}

async fn delete_hand_offs(tx: &DatabaseTransaction, space: Uuid, limit: u64) -> Result<u64, DbErr> {
    let keys = Entity::find()
        .select_only()
        .column(Column::Id)
        .filter(Column::SpaceId.eq(space))
        .order_by_asc(Column::Id)
        .limit(limit);
    Ok(Entity::delete_many()
        .filter(Column::SpaceId.eq(space))
        .filter(Column::Id.in_subquery(keys.into_query()))
        .exec(tx)
        .await?
        .rows_affected)
}
