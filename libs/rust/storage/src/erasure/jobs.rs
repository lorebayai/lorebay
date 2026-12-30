use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use futures_util::{FutureExt, future::BoxFuture};
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use opentelemetry::{
    KeyValue,
    metrics::{Counter, Meter},
};
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, Func, LockBehavior, LockType, Query};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend,
    EntityTrait, QueryFilter, QueryOrder, QuerySelect, Set,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::time::timeout;
use uuid::Uuid;

use super::journal::{journal_pending, move_mark};
use super::purge_rows::new_row;
use super::{BYTES, database_error, database_time, scope_kind};
use crate::entity::purge_rows::{Column as P, Entity as Rows, Model};
use crate::entity::{erasure_entries, erasure_tombstones};
use crate::{
    BlobStore, DeletionLate, ErasureCause, ErasureParts, ErasureRegistry, KeyRange, PurgeClass,
    PurgeFunction, PurgeRequest, Scope, Settings, StorageError, restore_keep_until,
};

// A claim outlasts the delete and the write it covers, so no second process takes live work.
const LEAST_CLAIM_TIME: Duration = Duration::from_secs(20);

/// Polls due rows every second in each work process after purge functions and owners are registered.
#[derive(Clone)]
pub struct PurgeJob {
    store: Arc<dyn BlobStore>,
    registry: ErasureRegistry,
    clock: Arc<dyn Clock>,
    late: DeletionLate,
    overdue: Counter<u64>,
    alerted: Arc<Mutex<HashSet<Uuid>>>,
    settings: Settings,
}

impl PurgeJob {
    /// Uses the context's bounded writes; `Clock` controls claims and alerts, the database controls due times.
    /// A deletion `late` past due is logged.
    pub fn new(
        store: Arc<dyn BlobStore>,
        registry: ErasureRegistry,
        clock: Arc<dyn Clock>,
        meter: Meter,
        (settings, late): (&Settings, DeletionLate),
    ) -> Self {
        Self {
            store,
            registry,
            clock,
            late,
            overdue: meter.u64_counter("lorebay.storage.purge.overdue").build(),
            alerted: Arc::new(Mutex::new(HashSet::new())),
            settings: *settings,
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
            let mut journal_after = None;
            every(context, self.settings.purge, async move || {
                let context = tick_context.clone();
                let job = job.clone();
                job.run_round(&context, &mut journal_after)
                    .await
                    .map_err(anyhow::Error::from)
            })
            .await
        }
        .boxed()
    }
}

type States = BTreeMap<String, Progress>;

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

#[derive(Debug, thiserror::Error)]
#[error("purge claim expired or was taken over")]
struct ClaimTakenOver;

struct Outcome {
    progress: States,
    done: bool,
    blocked: bool,
}

struct FunctionOutcome {
    progress: Progress,
    done: bool,
    blocked: bool,
}

impl PurgeJob {
    fn claim_time(&self, context: &JobContext) -> Duration {
        let call = self.settings.storage_timeout + context.database().write_time();
        LEAST_CLAIM_TIME.max(call * 2)
    }

    async fn run_round(
        &self,
        context: &JobContext,
        journal_after: &mut Option<(DateTimeWithTimeZone, Uuid)>,
    ) -> Result<(), StorageError> {
        if !self.prepare_round(context, journal_after).await? {
            return Ok(());
        }
        let mut active: Option<Model> = None;
        let mut parked = Vec::new();
        let mut blocked = HashSet::new();
        for _ in 0..self.settings.deletion_chunks {
            if context.is_stopping() {
                break;
            }
            if active
                .as_ref()
                .is_some_and(|row| row.class == PurgeClass::Day.as_str())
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
            if context.is_stopping() {
                self.release_claim(context, &row).await?;
                break;
            }
            match self.chunk(context, &row).await {
                Ok(outcome) if !outcome.done && !outcome.blocked => {
                    row.progress =
                        Some(serde_json::to_value(outcome.progress).map_err(anyhow::Error::from)?);
                    active = Some(row);
                }
                Ok(_) => {
                    blocked.insert(row.id);
                }
                Err(error) => {
                    if matches!(&error, StorageError::Other(source) if source.is::<ClaimTakenOver>())
                    {
                        tracing::debug!(purge_id = %row.id, "purge claim taken over");
                    } else {
                        tracing::error!(purge_id = %row.id, %error, "purge row failed");
                    }
                    blocked.insert(row.id);
                }
            }
        }
        Ok(())
    }

    async fn prepare_round(
        &self,
        context: &JobContext,
        journal_after: &mut Option<(DateTimeWithTimeZone, Uuid)>,
    ) -> Result<bool, StorageError> {
        context
            .step(self.alert(context.database().connection()))
            .await?;
        let store = self.store.as_ref();
        let store = (store, self.settings.storage_timeout);
        journal_pending(
            context,
            store,
            self.clock.as_ref(),
            journal_after,
            self.settings.deletion_journal,
        )
        .await?;
        if context.is_stopping() {
            return Ok(false);
        }
        context
            .step(move_mark(
                context.database(),
                self.store.capabilities().erasure_journal.is_some(),
            ))
            .await?;
        Ok(true)
    }

    async fn claim(
        &self,
        context: &JobContext,
        blocked: &HashSet<Uuid>,
        class: Option<PurgeClass>,
    ) -> Result<Option<Model>, StorageError> {
        for class in class.map_or_else(
            || vec![PurgeClass::Hour, PurgeClass::Day],
            |class| vec![class],
        ) {
            if context.is_stopping() {
                return Ok(None);
            }
            let claim_time = self.claim_time(context);
            let claimed = context
                .step(
                    context
                        .database()
                        .write(async |tx| self.claim_class(tx, blocked, class, claim_time).await),
                )
                .await
                .map_err(StorageError::from)?;
            if claimed.is_some() {
                return Ok(claimed);
            }
        }
        Ok(None)
    }

    async fn claim_class(
        &self,
        tx: &DatabaseTransaction,
        blocked: &HashSet<Uuid>,
        class: PurgeClass,
        claim_time: Duration,
    ) -> Result<Option<Model>, StorageError> {
        let now = timestamp(self.clock.now());
        let due = database_time(tx).await?;
        let mut query = Rows::find()
            .filter(P::Class.eq(class.as_str()))
            .filter(P::DoneAt.is_null())
            .filter(P::DueAt.lte(due))
            .filter(available(now))
            .filter(P::Id.is_not_in(blocked.iter().copied()))
            .order_by_asc(P::DueAt)
            .order_by_asc(P::Id)
            .limit(1);
        if self.store.capabilities().erasure_journal.is_some() {
            query = query.filter(journaled());
        }
        if let Some(keep_until) = restore_keep_until(tx).await.map_err(database_error)?
            && due < keep_until
        {
            query = query.filter(P::Cause.ne(BYTES));
        }
        if tx.get_database_backend() == DbBackend::Postgres {
            query = query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
        }
        let Some(row) = query.one(tx).await.map_err(database_error)? else {
            return Ok(None);
        };
        let mut update = Rows::update_many()
            .filter(P::Id.eq(row.id))
            .filter(available(now))
            .col_expr(
                P::Claim,
                Expr::expr(Func::coalesce([Expr::col(P::Claim), Expr::val(0)])).add(1),
            )
            .col_expr(
                P::ClaimedUntil,
                Expr::val(timestamp(self.clock.now() + claim_time)),
            )
            .col_expr(P::UpdatedAt, Expr::val(due));
        if !waiting(&row) {
            update = update.col_expr(P::Attempts, Expr::col(P::Attempts).add(1));
        }
        update.exec(tx).await.map_err(database_error)?;
        Rows::find_by_id(row.id)
            .one(tx)
            .await
            .map_err(database_error)
    }

    async fn release_claim(&self, context: &JobContext, row: &Model) -> Result<(), StorageError> {
        context
            .step(context.database().write(async |tx| {
                let now = timestamp(self.clock.now());
                let recorded_at = database_time(tx).await?;
                Rows::update_many()
                    .filter(P::Id.eq(row.id))
                    .filter(P::Claim.eq(row.claim))
                    .filter(P::ClaimedUntil.gt(now))
                    .filter(P::DoneAt.is_null())
                    .col_expr(P::ClaimedUntil, Expr::val(now))
                    .col_expr(P::UpdatedAt, Expr::val(recorded_at))
                    .exec(tx)
                    .await
                    .map_err(database_error)?;
                Ok::<_, StorageError>(())
            }))
            .await
            .map_err(StorageError::from)
    }

    async fn chunk(&self, context: &JobContext, row: &Model) -> Result<Outcome, StorageError> {
        if let Some(location) = &row.location {
            context
                .step(timeout(
                    self.settings.storage_timeout,
                    self.store.delete(location),
                ))
                .await
                .map_err(|_| anyhow::anyhow!("purge bytes delete timed out"))??;
        }
        let claim_time = self.claim_time(context);
        context
            .step(
                context
                    .database()
                    .write(async |tx| self.commit_chunk(tx, row, claim_time).await),
            )
            .await
            .map_err(StorageError::from)
    }

    async fn commit_chunk(
        &self,
        tx: &DatabaseTransaction,
        row: &Model,
        claim_time: Duration,
    ) -> Result<Outcome, StorageError> {
        let outcome = if row.cause == BYTES {
            Outcome {
                progress: States::new(),
                done: true,
                blocked: false,
            }
        } else {
            self.advance(tx, row).await?
        };
        let now = self.clock.now();
        let recorded_at = database_time(tx).await?;
        let result = Rows::update_many()
            .filter(P::Id.eq(row.id))
            .filter(P::Claim.eq(row.claim))
            .filter(P::ClaimedUntil.gt(timestamp(now)))
            .filter(P::DoneAt.is_null())
            .col_expr(
                P::Progress,
                Expr::val(serde_json::to_value(&outcome.progress).map_err(anyhow::Error::from)?),
            )
            .col_expr(P::UpdatedAt, Expr::val(recorded_at))
            .col_expr(
                P::ClaimedUntil,
                Expr::val(timestamp(if outcome.blocked {
                    now
                } else {
                    now + claim_time
                })),
            )
            .col_expr(P::DoneAt, Expr::val(outcome.done.then_some(recorded_at)))
            .exec(tx)
            .await
            .map_err(database_error)?;
        if result.rows_affected != 1 {
            return Err(StorageError::Other(ClaimTakenOver.into()));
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
        let functions = self
            .registry
            .functions(&scope, ErasureCause::parse(&row.cause)?)
            .ok_or_else(|| {
                anyhow::anyhow!("no purge function for {} {}", row.scope_kind, row.cause)
            })?;
        let parts = entry_parts(tx, row).await?;
        let mut states = states(row)?;
        let names: Vec<_> = if let Some(name) = &row.function {
            vec![name.as_str()]
        } else {
            functions.keys().map(String::as_str).collect()
        };
        for name in &names {
            if matches!(states.get(*name), Some(Progress::Done)) {
                continue;
            }
            let function = functions.get(*name).ok_or(StorageError::Corrupt)?;
            let target = PurgeTarget {
                scope: &scope,
                step_rows: self.settings.purge_step,
                split_rows: self.settings.deletion_split,
                function: function.as_ref(),
                part: parts.as_ref().and_then(|map| map.get(*name)),
            };
            let outcome =
                Self::advance_function(tx, row, target, states.remove(*name).unwrap_or_default())
                    .await?;
            states.insert(
                (*name).to_owned(),
                if outcome.done {
                    Progress::Done
                } else {
                    outcome.progress
                },
            );
            let done = names
                .iter()
                .all(|name| matches!(states.get(*name), Some(Progress::Done)));
            return Ok(Outcome {
                progress: states,
                done,
                blocked: outcome.blocked,
            });
        }
        Ok(Outcome {
            progress: states,
            done: true,
            blocked: false,
        })
    }

    async fn advance_function(
        tx: &DatabaseTransaction,
        row: &Model,
        target: PurgeTarget<'_>,
        progress: Progress,
    ) -> Result<FunctionOutcome, StorageError> {
        match progress {
            Progress::Initial => plan(tx, row, target, None).await,
            Progress::Planning { after } => plan(tx, row, target, Some(&after)).await,
            Progress::Purging { last_key } => purge(tx, row, target, last_key.as_deref()).await,
            Progress::Waiting => {
                let pending = Rows::find()
                    .filter(P::ParentId.eq(row.id))
                    .filter(P::Function.eq(target.function.name()))
                    .filter(P::DoneAt.is_null())
                    .one(tx)
                    .await
                    .map_err(database_error)?
                    .is_some();
                Ok(FunctionOutcome {
                    progress: Progress::Waiting,
                    done: !pending,
                    blocked: pending,
                })
            }
            Progress::Done => Ok(FunctionOutcome {
                progress,
                done: true,
                blocked: false,
            }),
        }
    }
    async fn alert(&self, database: &DatabaseConnection) -> Result<(), StorageError> {
        let mut overdue = HashSet::new();
        let thresholds = [
            (PurgeClass::Hour, self.late.first),
            (PurgeClass::Day, self.late.urgent),
        ];
        for (class, threshold) in thresholds {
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

async fn insert_children(
    tx: &DatabaseTransaction,
    parent: &Model,
    function: &str,
    ranges: Vec<KeyRange>,
    after: Option<&str>,
) -> Result<Progress, StorageError> {
    let now = database_time(tx).await?;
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
        let mut row = new_row(now);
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
            serde_json::to_value(BTreeMap::from([(
                function,
                Progress::Purging { last_key: None },
            )]))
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

fn states(row: &Model) -> Result<States, StorageError> {
    row.progress
        .clone()
        .map(serde_json::from_value)
        .transpose()
        .map_err(anyhow::Error::from)
        .map(|value| value.unwrap_or_default())
        .map_err(StorageError::from)
}

fn waiting(row: &Model) -> bool {
    states(row).is_ok_and(|states| {
        states
            .values()
            .find(|state| !matches!(state, Progress::Done))
            .is_some_and(|state| matches!(state, Progress::Waiting))
    })
}

fn available(now: DateTimeWithTimeZone) -> Condition {
    Condition::any()
        .add(P::ClaimedUntil.is_null())
        .add(P::ClaimedUntil.lte(now))
}

fn journaled() -> Condition {
    use erasure_entries::{Column as E, Entity as Entries};
    use erasure_tombstones::{Column as T, Entity as Tombstones};
    let unjournaled = Query::select()
        .expr(Expr::val(1))
        .from(Tombstones)
        .inner_join(
            Entries,
            Expr::col((Entries, E::Id)).eq(Expr::col((Tombstones, T::EntryId))),
        )
        .and_where(Expr::col((Tombstones, T::Id)).eq(Expr::col((Rows, P::TombstoneId))))
        .and_where(Expr::col((Entries, E::JournaledAt)).is_null())
        .to_owned();
    Condition::any()
        .add(P::TombstoneId.is_null())
        .add(Expr::exists(unjournaled).not())
}

fn timestamp(time: SystemTime) -> DateTimeWithTimeZone {
    DateTimeUtc::from(time).into()
}

#[derive(Clone, Copy)]
struct PurgeTarget<'a> {
    step_rows: u64,
    split_rows: u64,
    scope: &'a Scope,
    function: &'a dyn PurgeFunction,
    part: Option<&'a Value>,
}

async fn entry_parts(
    tx: &DatabaseTransaction,
    row: &Model,
) -> Result<Option<ErasureParts>, StorageError> {
    let tombstone_id = match (row.tombstone_id, row.parent_id) {
        (Some(id), _) => id,
        (None, Some(parent_id)) => Rows::find_by_id(parent_id)
            .select_only()
            .column(P::TombstoneId)
            .into_tuple::<Option<Uuid>>()
            .one(tx)
            .await
            .map_err(database_error)?
            .flatten()
            .ok_or(StorageError::Corrupt)?,
        (None, None) => return Ok(None),
    };
    let query = Query::select()
        .column((erasure_entries::Entity, erasure_entries::Column::Parts))
        .from(erasure_tombstones::Entity)
        .inner_join(
            erasure_entries::Entity,
            Expr::col((erasure_entries::Entity, erasure_entries::Column::Id)).eq(Expr::col((
                erasure_tombstones::Entity,
                erasure_tombstones::Column::EntryId,
            ))),
        )
        .and_where(
            Expr::col((erasure_tombstones::Entity, erasure_tombstones::Column::Id))
                .eq(tombstone_id),
        )
        .to_owned();
    let Some(found) = tx.query_one(&query).await.map_err(database_error)? else {
        return Err(StorageError::Corrupt);
    };
    let raw: Value = found.try_get("", "parts").map_err(database_error)?;
    let parts: ErasureParts = serde_json::from_value(raw).map_err(|_| StorageError::Corrupt)?;
    Ok(Some(parts))
}

async fn plan(
    tx: &DatabaseTransaction,
    row: &Model,
    target: PurgeTarget<'_>,
    after: Option<&str>,
) -> Result<FunctionOutcome, StorageError> {
    let ranges = target
        .function
        .split(tx, target.scope, after, target.split_rows)
        .await?;
    if !ranges.is_empty() {
        let progress = insert_children(tx, row, target.function.name(), ranges, after).await?;
        return Ok(FunctionOutcome {
            progress,
            done: false,
            blocked: false,
        });
    }
    if after.is_some() {
        return Ok(FunctionOutcome {
            progress: Progress::Waiting,
            done: false,
            blocked: false,
        });
    }
    purge(tx, row, target, None).await
}

async fn purge(
    tx: &DatabaseTransaction,
    row: &Model,
    target: PurgeTarget<'_>,
    last_key: Option<&str>,
) -> Result<FunctionOutcome, StorageError> {
    let request = PurgeRequest {
        scope: target.scope,
        step_rows: target.step_rows,
        from: last_key.or(row.key_from.as_deref()),
        to: row.key_to.as_deref(),
        class: PurgeClass::parse(&row.class)?,
        part: target.part,
    };
    let step = target.function.purge(tx, &request).await?;
    let blocked = !step.done
        && step
            .last_key
            .as_deref()
            .is_none_or(|key| Some(key) == last_key);
    Ok(FunctionOutcome {
        progress: Progress::Purging {
            last_key: step.last_key.or_else(|| last_key.map(str::to_owned)),
        },
        done: step.done,
        blocked,
    })
}
