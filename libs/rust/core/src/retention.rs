use std::time::Duration;

use anyhow::{Context, Result};
use futures_util::future::BoxFuture;
use lorebay_database::{RetentionChild, RetentionRule};
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use sea_orm::sea_query::{Expr, ExprTrait, LockBehavior, LockType, Order, Query};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr};
use uuid::Uuid;

use crate::domain::live_database_now;
use crate::entity::{export, export_contents as contents};
use crate::{LibraryState, Settings};

const EXPORT_RETENTION_LEASE: LeaseKey = LeaseKey::new(20);

/// Seen-state and Home-open retention rules use precise timestamps for their cutoff.
pub fn retention_rules(settings: &Settings) -> Vec<RetentionRule> {
    vec![
        RetentionRule::builder()
            .table("trim_plan")
            .age_column("discard_at")
            .window(Duration::ZERO)
            .children(
                [
                    RetentionChild {
                        table: "trim_run",
                        foreign_key: "plan_id",
                        parent_key: "id",
                    },
                    RetentionChild {
                        table: "trim_plan_version",
                        foreign_key: "plan_id",
                        parent_key: "id",
                    },
                ]
                .as_slice(),
            )
            .build(),
        RetentionRule::builder()
            .table("seen_change")
            .age_column("event_time")
            .window(settings.catch_up)
            .build(),
        RetentionRule::builder()
            .table("seen_position")
            .age_column("created_at")
            .window(settings.catch_up)
            .build(),
        RetentionRule::builder()
            .table("last_look")
            .age_column("looked_at")
            .window(settings.catch_up)
            .build(),
        RetentionRule::builder()
            .table("home_open")
            .age_column("opened_at")
            .window(settings.catch_up)
            .build(),
        RetentionRule::builder()
            .table("space_step_up")
            .age_column("expires_at")
            .window(Duration::from_secs(24 * 60 * 60))
            .build(),
        RetentionRule::builder()
            .table("space_request_opener")
            .age_column("sent_at")
            .window(Duration::from_secs(10 * 60))
            .build(),
    ]
}

pub(crate) struct ExportRetentionJob;

impl Job for ExportRetentionJob {
    fn key(&self) -> &str {
        "core.retain_exports"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(EXPORT_RETENTION_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick = context.clone();
        Box::pin(async move {
            let state = context
                .parts()
                .get::<LibraryState>()
                .context("export retention needs the library state")?;
            let kept = state.settings().core.export_record_kept;
            every(context, context.clean_up_every(), async move || {
                sweep(&tick, kept).await
            })
            .await
        })
    }
}

async fn sweep(context: &JobContext, kept: Duration) -> Result<()> {
    let database = context.database();
    while !context.is_stopping()
        && context
            .step(database.write(async |tx| remove_contents(tx, context.clean_up_batch()).await))
            .await?
            >= context.clean_up_batch()
    {}
    let remove =
        async |tx: &DatabaseTransaction| remove_exports(tx, kept, context.clean_up_batch()).await;
    while !context.is_stopping()
        && context.step(database.write(remove)).await? >= context.clean_up_batch()
    {}
    Ok(())
}

async fn remove_contents(tx: &DatabaseTransaction, limit: u64) -> Result<u64, DbErr> {
    use contents::Column as C;
    use export::Column as E;
    let now = live_database_now(tx).await?;
    let key = [C::TenantId, C::ExportId, C::ScopeKind, C::ScopeId];
    let mut rows = Query::select();
    rows.columns(key.map(|column| (contents::Entity, column)))
        .from(export::Entity)
        .inner_join(
            contents::Entity,
            Expr::col((export::Entity, E::Id)).eq(Expr::col((contents::Entity, C::ExportId))),
        )
        .and_where(E::RetainUntil.lt(now.fixed_offset()))
        .order_by(E::RetainUntil, Order::Asc)
        .limit(limit);
    if tx.get_database_backend() == DbBackend::Postgres {
        rows.lock_with_tables_behavior(
            LockType::Update,
            [export::Entity],
            LockBehavior::SkipLocked,
        );
    }
    let rows = tx
        .query_all(
            Query::delete()
                .from_table(contents::Entity)
                .and_where(Expr::tuple(key.map(Expr::col)).in_subquery(rows))
                .returning_col(C::ExportId),
        )
        .await?;
    let mut ids = rows
        .iter()
        .map(|row| row.try_get_by_index::<Uuid>(0))
        .collect::<Result<Vec<_>, _>>()?;
    ids.sort_unstable();
    ids.dedup();
    if !ids.is_empty() {
        // The parent lock fences publication even if the clock moves back after this batch.
        tx.execute(
            Query::update()
                .table(export::Entity)
                .value(E::RunningScope, None::<String>)
                .and_where(E::Id.is_in(ids))
                .and_where(E::RunningScope.is_not_null()),
        )
        .await?;
    }
    Ok(rows.len() as u64)
}

async fn remove_exports(
    tx: &DatabaseTransaction,
    kept: Duration,
    limit: u64,
) -> Result<u64, DbErr> {
    use contents::Column as C;
    use export::Column as E;
    let cutoff = live_database_now(tx).await? - kept;
    let mut parents = Query::select();
    parents
        .column(E::Id)
        .from(export::Entity)
        .and_where(E::RetainUntil.lt(cutoff.fixed_offset()))
        .and_where(
            Expr::exists(
                Query::select()
                    .expr(Expr::val(1))
                    .from(contents::Entity)
                    .and_where(Expr::col(C::ExportId).eq(Expr::col((export::Entity, E::Id))))
                    .take(),
            )
            .not(),
        )
        .limit(limit);
    if tx.get_database_backend() == DbBackend::Postgres {
        parents.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    }
    Ok(tx
        .execute(
            Query::delete()
                .from_table(export::Entity)
                .and_where(E::Id.in_subquery(parents)),
        )
        .await?
        .rows_affected())
}
