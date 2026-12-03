use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, RetentionRule};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, LockBehavior, LockType, Query};

use crate::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};

/// Lease shared by runners that apply the retention rules.
pub const RETENTION_LEASE: LeaseKey = LeaseKey::new(1);
/// Time between retention sweeps.
pub const RETENTION_INTERVAL: Duration = Duration::from_secs(3_600);
/// Maximum number of rows claimed in one retention transaction.
pub const RETENTION_BATCH: u64 = 1_000;

/// Deletes rows past each rule's window, children first, in batches of `RETENTION_BATCH` claimed rows.
#[derive(Clone, Debug)]
pub struct RetentionJob {
    rules: Vec<RetentionRule>,
}

impl RetentionJob {
    pub fn new(rules: Vec<RetentionRule>) -> Self {
        Self { rules }
    }
}

impl Job for RetentionJob {
    fn key(&self) -> &str {
        "retention"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(RETENTION_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let tick_context = context.clone();
            let rules: Arc<[RetentionRule]> = Arc::from(self.rules.as_slice());
            every(context, RETENTION_INTERVAL, async move || {
                let tick_context = tick_context.clone();
                let rules = rules.clone();
                sweep(&tick_context, &rules).await
            })
            .await
        })
    }
}

async fn sweep(context: &JobContext, rules: &[RetentionRule]) -> Result<()> {
    for rule in rules {
        if context.is_stopping() {
            break;
        }
        let cutoff = Utc::now()
            .checked_sub_signed(TimeDelta::from_std(rule.window)?)
            .context("retention cutoff is outside the timestamp range")?;
        let expired = Expr::col(Alias::new(rule.age_column)).lt(cutoff);
        for child in rule.children {
            let expired_parents = Query::select()
                .column(Alias::new(child.parent_key))
                .from(Alias::new(rule.table))
                .and_where(expired.clone())
                .to_owned();
            let filter = Expr::col(Alias::new(child.foreign_key)).in_subquery(expired_parents);
            delete_batches(context, child.table, filter).await?;
        }
        delete_batches(context, rule.table, expired).await?;
    }
    Ok(())
}

async fn delete_batches(context: &JobContext, table: &str, filter: Expr) -> Result<()> {
    let database = context.database();
    let table = Alias::new(table);
    let handle = Alias::new(match database.backend() {
        Backend::Postgres => "ctid",
        Backend::Sqlite => "rowid",
    });
    let mut claim = Query::select();
    claim
        .column(handle.clone())
        .from(table.clone())
        .and_where(filter)
        .limit(RETENTION_BATCH);
    if database.backend() == Backend::Postgres {
        claim.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
    }
    let delete = Query::delete()
        .from_table(table)
        .and_where(Expr::col(handle).in_subquery(claim))
        .to_owned();

    while !context.is_stopping() {
        let deleted = context
            .step(database.write(async |transaction| transaction.execute(&delete).await))
            .await?;
        if deleted.rows_affected() < RETENTION_BATCH {
            break;
        }
    }
    Ok(())
}
