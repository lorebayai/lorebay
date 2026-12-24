use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_core::{delete_batch, delete_scope_agent_deliveries, purge_row_batches};
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction};
use serde_json::Value;

use crate::entity::consent_hand_off::{Column, Entity};
use crate::repository::agent_sign_in::AgentSignInRepository;

/// Registers the removal of consent hand-offs, session deliveries and runs' bindings for deleted spaces.
pub fn space_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(SpaceRowsPurge)]
}

const NAME: &str = "auth.space_rows";
const PURGE_STEPS: usize = 3;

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
        Box::pin(purge_row_batches(
            tx,
            request,
            ScopeKind::Space,
            PURGE_STEPS,
            move |step, limit| async move {
                match step {
                    0 => {
                        let delete =
                            delete_batch(Entity, Column::SpaceId.eq(request.scope.id), limit);
                        let deleted = tx.execute(&delete).await.map_err(anyhow::Error::from)?;
                        Ok(deleted.rows_affected())
                    }
                    1 => delete_scope_agent_deliveries(tx, request.scope, limit).await,
                    // A run outlives its space: it keeps its sign-in and starts no session.
                    _ => Ok(AgentSignInRepository::builder()
                        .connection(tx)
                        .build()
                        .clear_space(request.scope.id, limit)
                        .await
                        .map_err(anyhow::Error::from)?),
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
