use std::sync::Arc;

use futures_util::future::BoxFuture;
use lorebay_storage::{
    ErasureCause, KeyRange, PurgeFunction, PurgeRequest, PurgeStep, Scope, ScopeKind, StorageError,
};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction};
use serde_json::Value;

use super::space_rows_purge::{delete_batch, purge_row_batches};
use crate::entity::{trim_plan as plan, trim_plan_version as candidate, trim_run as run};

/// Removes trim records before their space, tenant or lead is purged.
pub fn trim_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    [ScopeKind::Tenant, ScopeKind::Space, ScopeKind::Account]
        .map(|kind| Arc::new(TrimPurge(kind)) as Arc<dyn PurgeFunction>)
        .into()
}

struct TrimPurge(ScopeKind);

impl PurgeFunction for TrimPurge {
    fn name(&self) -> &'static str {
        "core.0_trim"
    }
    fn scope_kind(&self) -> ScopeKind {
        self.0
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
            self.0,
            3,
            async |step, limit| {
                let scope = request.scope;
                let plans = Query::select()
                    .column(plan::Column::Id)
                    .from(plan::Entity)
                    .cond_where(plan_scope(scope)?)
                    .to_owned();
                let query = match step {
                    0 => delete_batch(
                        run::Entity,
                        Expr::col(run::Column::PlanId).in_subquery(plans),
                        limit,
                    ),
                    1 => delete_batch(
                        candidate::Entity,
                        Expr::col(candidate::Column::PlanId).in_subquery(plans),
                        limit,
                    ),
                    _ => delete_batch(plan::Entity, plan_scope(scope)?, limit),
                };
                Ok(tx
                    .execute(&query)
                    .await
                    .map_err(anyhow::Error::from)?
                    .rows_affected())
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

fn plan_scope(scope: &Scope) -> Result<Condition, StorageError> {
    let column = match scope.kind {
        ScopeKind::Account => plan::Column::LeadAccountId,
        ScopeKind::Space => plan::Column::SpaceId,
        ScopeKind::Tenant => plan::Column::TenantId,
        _ => return Err(StorageError::Corrupt),
    };
    Ok(Condition::all().add(column.eq(scope.id)))
}
