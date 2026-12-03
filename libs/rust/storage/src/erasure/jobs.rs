use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_database::WriteError;
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use opentelemetry::{
    KeyValue,
    metrics::{Counter, Meter},
};
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, Func, LockBehavior, LockType};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend,
    EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
};
use serde::{Deserialize, Serialize};
use tokio::time::timeout;
use uuid::Uuid;

use super::purge_rows::new_row;
use super::{database_error, scope_kind};
use crate::entity::purge_rows::{Column as P, Entity as Rows, Model};
use crate::{
    BlobStore, ErasureCause, ErasureRegistry, KeyRange, PurgeClass, PurgeRequest, Scope,
    StorageError,
};

const CLAIM_TIME: Duration = Duration::from_secs(20);
const SPLIT_ROWS: u64 = 10_000;
const PURGE_INTERVAL: Duration = Duration::from_secs(1);
const DELETE_TIMEOUT: Duration = Duration::from_secs(5);
const ROUND_CHUNKS: usize = 1_000;
const HOUR_ALERT: Duration = Duration::from_secs(30 * 60);
const DAY_ALERT: Duration = Duration::from_secs(12 * 60 * 60);

/// Polls due rows every second in each work process after purge functions and owners are registered.
#[derive(Clone)]
pub struct PurgeJob {
    store: Arc<dyn BlobStore>,
    registry: ErasureRegistry,
    clock: Arc<dyn Clock>,
    overdue: Counter<u64>,
    alerted: Arc<Mutex<HashSet<Uuid>>>,
}

impl PurgeJob {
    /// Uses `JobContext`'s database and records overdue obligations through `meter`.
    pub fn new(
        store: Arc<dyn BlobStore>,
        registry: ErasureRegistry,
        clock: Arc<dyn Clock>,
        meter: Meter,
    ) -> Self {
        Self {
            store,
            registry,
            clock,
            overdue: meter.u64_counter("lorebay.storage.purge.overdue").build(),
            alerted: Arc::new(Mutex::new(HashSet::new())),
        }
    }
}

impl Job for PurgeJob {
    fn key(&self) -> &str {
        "storage.purge"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        let job = self.clone();
        let tick_context = context.clone();
        async move {
            every(context, PURGE_INTERVAL, async move || {
                let context = tick_context.clone();
                let job = job.clone();
                job.run_round(&context).await.map_err(anyhow::Error::from)
            })
            .await
        }
        .boxed()
    }
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
enum Progress {
    Done,
    #[default]
    Initial,
    Planning {
        after: String,
    },
    Purging {
        last_key: Option<String>,
    },
    Waiting,
}

struct Outcome {
    progress: Progress,
    done: bool,
    blocked: bool,
}

impl PurgeJob {
    async fn run_round(&self, context: &JobContext) -> Result<(), StorageError> {
        context
            .step(self.alert(context.database().connection()))
            .await?;
        let mut active: Option<Model> = None;
        let mut parked = Vec::new();
        let mut blocked = HashSet::new();
        for _ in 0..ROUND_CHUNKS {
            if context.is_stopping() {
                break;
            }
            if active.as_ref().is_some_and(|row| row.class == "day")
                && let Some(hour) = self
                    .claim(context, &blocked, Some(PurgeClass::Hour))
                    .await?
            {
                parked.extend(active.take());
                active = Some(hour);
            }
            if active.is_none() {
                active = parked.pop();
            }
            if active.is_none() {
                active = self.claim(context, &blocked, None).await?;
            }
            let Some(mut row) = active.take() else { break };
            let outcome = self.chunk(context, &row).await?;
            if outcome.done || outcome.blocked {
                blocked.insert(row.id);
            } else {
                row.progress =
                    Some(serde_json::to_value(outcome.progress).map_err(anyhow::Error::from)?);
                active = Some(row);
            }
        }
        Ok(())
    }

    async fn claim(
        &self,
        context: &JobContext,
        blocked: &HashSet<Uuid>,
        class: Option<PurgeClass>,
    ) -> Result<Option<Model>, StorageError> {
        context
            .step(
                context
                    .database()
                    .write(async |tx| self.claim_row(tx, blocked, class).await),
            )
            .await
            .map_err(write_error)
    }

    async fn claim_row(
        &self,
        tx: &DatabaseTransaction,
        blocked: &HashSet<Uuid>,
        class: Option<PurgeClass>,
    ) -> Result<Option<Model>, StorageError> {
        let now = timestamp(self.clock.now());
        let mut query = Rows::find()
            .filter(P::DoneAt.is_null())
            .filter(P::DueAt.lte(now))
            .filter(available(now))
            .filter(P::Id.is_not_in(blocked.iter().copied()))
            .order_by_desc(P::Class)
            .order_by_asc(P::DueAt)
            .order_by_asc(P::Id);
        if let Some(class) = class {
            query = query.filter(P::Class.eq(class.as_str()));
        }
        if tx.get_database_backend() == DbBackend::Postgres {
            query = query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
        }
        let Some(row) = query.one(tx).await.map_err(database_error)? else {
            return Ok(None);
        };
        Rows::update_many()
            .filter(P::Id.eq(row.id))
            .filter(available(now))
            .col_expr(
                P::Claim,
                Expr::expr(Func::coalesce([Expr::col(P::Claim), Expr::val(0)])).add(1),
            )
            .col_expr(P::Attempts, Expr::col(P::Attempts).add(1))
            .col_expr(
                P::ClaimedUntil,
                Expr::val(timestamp(self.clock.now() + CLAIM_TIME)),
            )
            .col_expr(P::UpdatedAt, Expr::val(now))
            .exec(tx)
            .await
            .map_err(database_error)?;
        let claimed = Rows::find_by_id(row.id)
            .one(tx)
            .await
            .map_err(database_error)?;
        Ok(claimed)
    }

    async fn chunk(&self, context: &JobContext, row: &Model) -> Result<Outcome, StorageError> {
        if let Some(location) = &row.location {
            context
                .step(timeout(DELETE_TIMEOUT, self.store.delete(location)))
                .await
                .map_err(|_| anyhow::anyhow!("purge bytes delete timed out"))??;
        }
        context
            .step(
                context
                    .database()
                    .write(async |tx| self.commit_chunk(tx, row).await),
            )
            .await
            .map_err(write_error)
    }

    async fn commit_chunk(
        &self,
        tx: &DatabaseTransaction,
        row: &Model,
    ) -> Result<Outcome, StorageError> {
        let outcome = if row.cause == "bytes" {
            Outcome {
                progress: Progress::Done,
                done: true,
                blocked: false,
            }
        } else {
            self.advance(tx, row).await?
        };
        let now = self.clock.now();
        let result = Rows::update_many()
            .filter(P::Id.eq(row.id))
            .filter(P::Claim.eq(row.claim))
            .filter(P::ClaimedUntil.gt(timestamp(now)))
            .filter(P::DoneAt.is_null())
            .col_expr(
                P::Progress,
                Expr::val(serde_json::to_value(&outcome.progress).map_err(anyhow::Error::from)?),
            )
            .col_expr(P::UpdatedAt, Expr::val(timestamp(now)))
            .col_expr(
                P::ClaimedUntil,
                Expr::val(timestamp(if outcome.blocked {
                    now
                } else {
                    now + CLAIM_TIME
                })),
            )
            .col_expr(P::DoneAt, Expr::val(outcome.done.then(|| timestamp(now))))
            .exec(tx)
            .await
            .map_err(database_error)?;
        if result.rows_affected != 1 {
            return Err(anyhow::anyhow!("purge claim expired or was taken over").into());
        }
        Ok(outcome)
    }

    async fn advance(
        &self,
        tx: &DatabaseTransaction,
        row: &Model,
    ) -> Result<Outcome, StorageError> {
        let scope = Scope {
            kind: scope_kind(&row.scope_kind)?,
            id: row.scope_id.ok_or(StorageError::Corrupt)?,
        };
        let progress: Progress = row
            .progress
            .clone()
            .map(serde_json::from_value)
            .transpose()
            .map_err(anyhow::Error::from)?
            .unwrap_or_default();
        match progress {
            Progress::Initial => self.plan(tx, row, &scope, None).await,
            Progress::Planning { after } => self.plan(tx, row, &scope, Some(&after)).await,
            Progress::Purging { last_key } => {
                self.purge(tx, row, &scope, last_key.as_deref()).await
            }
            Progress::Waiting => {
                let pending = Rows::find()
                    .filter(P::ParentId.eq(row.id))
                    .filter(P::DoneAt.is_null())
                    .one(tx)
                    .await
                    .map_err(database_error)?
                    .is_some();
                Ok(Outcome {
                    progress: if pending {
                        Progress::Waiting
                    } else {
                        Progress::Done
                    },
                    done: !pending,
                    blocked: pending,
                })
            }
            Progress::Done => Ok(Outcome {
                progress,
                done: true,
                blocked: false,
            }),
        }
    }

    async fn plan(
        &self,
        tx: &DatabaseTransaction,
        row: &Model,
        scope: &Scope,
        after: Option<&str>,
    ) -> Result<Outcome, StorageError> {
        let function = self
            .registry
            .function(scope, ErasureCause::parse(&row.cause)?)
            .ok_or_else(|| {
                anyhow::anyhow!("no purge function for {} {}", row.scope_kind, row.cause)
            })?;
        let ranges = function.split(tx, scope, after, SPLIT_ROWS).await?;
        if !ranges.is_empty() {
            let progress = insert_children(tx, row, function.name(), ranges, after).await?;
            return Ok(Outcome {
                progress,
                done: false,
                blocked: false,
            });
        }
        if after.is_some() {
            return Ok(Outcome {
                progress: Progress::Waiting,
                done: false,
                blocked: false,
            });
        }
        self.purge(tx, row, scope, None).await
    }

    async fn purge(
        &self,
        tx: &DatabaseTransaction,
        row: &Model,
        scope: &Scope,
        last_key: Option<&str>,
    ) -> Result<Outcome, StorageError> {
        let function = self
            .registry
            .function(scope, ErasureCause::parse(&row.cause)?)
            .ok_or(StorageError::Corrupt)?;
        if row
            .function
            .as_deref()
            .is_some_and(|name| name != function.name())
        {
            return Err(anyhow::anyhow!("purge function changed for a pending child row").into());
        }
        let request = PurgeRequest {
            scope,
            from: last_key.or(row.key_from.as_deref()),
            to: row.key_to.as_deref(),
            class: PurgeClass::parse(&row.class)?,
        };
        let step = function.purge(tx, &request).await?;
        let progress = Progress::Purging {
            last_key: step
                .last_key
                .clone()
                .or_else(|| last_key.map(str::to_owned)),
        };
        let blocked = !step.done && step.last_key.as_deref() == last_key;
        Ok(Outcome {
            progress,
            done: step.done,
            blocked,
        })
    }

    async fn alert(&self, database: &DatabaseConnection) -> Result<(), StorageError> {
        let mut overdue = HashSet::new();
        for (class, threshold) in [(PurgeClass::Hour, HOUR_ALERT), (PurgeClass::Day, DAY_ALERT)] {
            let oldest = Rows::find()
                .filter(P::Class.eq(class.as_str()))
                .filter(P::DoneAt.is_null())
                .order_by_asc(P::DueAt)
                .one(database)
                .await
                .map_err(database_error)?;
            let Some(row) = oldest else { continue };
            let age = self
                .clock
                .now()
                .duration_since(SystemTime::from(row.due_at))
                .unwrap_or_default();
            if age < threshold {
                continue;
            }
            overdue.insert(row.id);
            let first = self
                .alerted
                .lock()
                .map_err(|_| anyhow::anyhow!("purge alert lock poisoned"))?
                .insert(row.id);
            if first {
                tracing::error!(class = class.as_str(), purge_id = %row.id, overdue_seconds = age.as_secs(), "purge target overdue");
                self.overdue
                    .add(1, &[KeyValue::new("class", class.as_str())]);
            }
        }
        self.alerted
            .lock()
            .map_err(|_| anyhow::anyhow!("purge alert lock poisoned"))?
            .retain(|id| overdue.contains(id));
        Ok(())
    }
}

fn write_error(error: WriteError<StorageError>) -> StorageError {
    match error {
        WriteError::Operation(error) => error,
        error => StorageError::Other(error.into()),
    }
}

fn available(now: DateTimeWithTimeZone) -> Condition {
    Condition::any()
        .add(P::ClaimedUntil.is_null())
        .add(P::ClaimedUntil.lte(now))
}

fn timestamp(time: SystemTime) -> DateTimeWithTimeZone {
    DateTimeUtc::from(time).into()
}

async fn insert_children(
    tx: &DatabaseTransaction,
    parent: &Model,
    function: &str,
    ranges: Vec<KeyRange>,
    after: Option<&str>,
) -> Result<Progress, StorageError> {
    let mut previous = after.map(str::to_owned);
    let mut ranges = ranges.into_iter().peekable();
    while let Some(range) = ranges.next() {
        if range.from.as_deref() != previous.as_deref()
            || previous
                .as_ref()
                .zip(range.to.as_ref())
                .is_some_and(|(from, to)| from >= to)
            || (range.to.is_none() && ranges.peek().is_some())
        {
            return Err(anyhow::anyhow!("split ranges must advance contiguously").into());
        }
        let mut row = new_row(parent.created_at);
        row.parent_id = Set(Some(parent.id));
        row.function = Set(Some(function.to_owned()));
        row.scope_kind = Set(parent.scope_kind.clone());
        row.scope_id = Set(parent.scope_id);
        row.cause = Set(parent.cause.clone());
        row.class = Set(parent.class.clone());
        row.due_at = Set(parent.due_at);
        row.key_from = Set(previous);
        row.key_to = Set(range.to.clone());
        row.progress = Set(Some(
            serde_json::to_value(Progress::Purging { last_key: None })
                .map_err(anyhow::Error::from)?,
        ));
        Rows::insert(row).exec(tx).await.map_err(database_error)?;
        if range.to.is_none() {
            return Ok(Progress::Waiting);
        }
        previous = range.to;
    }
    previous
        .map(|after| Progress::Planning { after })
        .ok_or(StorageError::Corrupt)
}
