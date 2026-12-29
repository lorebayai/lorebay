use std::future::ready;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use futures_util::{
    FutureExt, StreamExt, TryStreamExt,
    future::BoxFuture,
    stream::{self, BoxStream},
};
use lorebay_config::{DurationText, Group};
use lorebay_database::{Database, WriteError};
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect, Set,
};
use thiserror::Error;
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::purge_rows::{Column as P, Entity as PurgeRows};
use crate::entity::restore_state::{ActiveModel, Entity, Model};
use crate::erasure::{BYTES, database_now};
use crate::{BlobObject, BlobStore, PurgeClass, Root, StorageError};

const RESTORE_MARK_LEASE: LeaseKey = LeaseKey::new(26);
const DAY_SECONDS: u64 = 24 * 3_600;
const DEFAULT_KEEP_AFTER_RESTORE: Duration = Duration::from_secs(35 * DAY_SECONDS);
const KEEP_AFTER_RESTORE_MIN: Duration = Duration::from_secs(DAY_SECONDS);
const KEEP_AFTER_RESTORE_MAX: Duration = Duration::from_secs(365 * DAY_SECONDS);
const KEEP_PREFIX: &str = "keep-";

/// Refusals returned while releasing a restore hold.
#[derive(Debug, Error)]
pub enum ReleaseError {
    #[error("database error: {0}")]
    Database(#[from] DbErr),
    #[error("store marks advanced; rerun restore release with hold {0}")]
    HoldChanged(Uuid),
    #[error("hold ID does not match the current restore hold")]
    HoldMismatch,
}

/// Outcome of starting a restore release against the observed store marks.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReleasePlan {
    AlreadyReleased {
        seq: i64,
        keep_until: Option<DateTimeWithTimeZone>,
    },
    Proceed {
        keep_until: DateTimeWithTimeZone,
        observed_seq: i64,
    },
}

/// The timestamps left by the most recent restore release.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RestoreWindow {
    pub released_at: Option<DateTimeWithTimeZone>,
    pub keep_until: Option<DateTimeWithTimeZone>,
}

/// The database and store times observed when a restore hold opened.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RestoreHold {
    pub id: Uuid,
    pub point: Option<DateTimeWithTimeZone>,
    pub newest_mark: Option<DateTimeWithTimeZone>,
}

/// Restore marks under one configured storage root.
#[derive(Clone)]
pub struct RestoreMarks {
    store: Arc<dyn BlobStore>,
    root: Root,
    call_time: Duration,
}

impl RestoreMarks {
    pub fn new(store: Arc<dyn BlobStore>, root: Root, call_time: Duration) -> Self {
        Self {
            store,
            root,
            call_time,
        }
    }

    pub fn has_journal(&self) -> bool {
        self.store.capabilities().erasure_journal.is_some()
    }

    /// Lists the store before taking the row lock so a concurrent mark cannot cause a hold.
    pub async fn latest(&self) -> Result<Option<(i64, SystemTime)>> {
        let prefix = self.root.marks_prefix();
        self.pages(&prefix)
            .try_fold(None::<(i64, SystemTime)>, |latest, objects| {
                let newest = objects
                    .into_iter()
                    .filter_map(|object| {
                        mark_number(&prefix, &object.location).map(|seq| (seq, object.modified_at))
                    })
                    .max();
                ready(Ok(latest.max(newest)))
            })
            .await
    }

    /// Reads the latest post-restore retention deadline saved in the store.
    pub async fn latest_keep_until(&self) -> Result<Option<SystemTime>> {
        let prefix = self.root.marks_prefix();
        self.pages(&prefix)
            .try_fold(None::<SystemTime>, |latest, objects| {
                let newest = objects
                    .into_iter()
                    .filter_map(|object| keep_time(&prefix, &object.location))
                    .max();
                ready(Ok(latest.max(newest)))
            })
            .await
    }

    /// Writes a retention deadline object rounded up to milliseconds and deletes strictly older ones.
    pub async fn publish_keep_until(&self, until: SystemTime) -> Result<()> {
        let prefix = self.root.marks_prefix();
        let millis = ceil_millis(until);
        let encoded = SystemTime::UNIX_EPOCH + Duration::from_millis(millis);
        let location = format!("{prefix}{KEEP_PREFIX}{millis:020}");
        create_if_absent(self.store.as_ref(), self.call_time, &location).await?;
        let mut pages = self.pages(&prefix);
        while let Some(objects) = pages.try_next().await? {
            for object in objects {
                if object.location != location
                    && keep_time(&prefix, &object.location).is_some_and(|old| old < encoded)
                {
                    let delete = self.store.delete(&object.location);
                    timeout(self.call_time, delete).await??;
                }
            }
        }
        Ok(())
    }

    /// Publishes a mark sequence number, treating an existing mark as already published.
    pub async fn publish_mark(&self, seq: i64) -> Result<()> {
        let location = format!("{}{seq:020}", self.root.marks_prefix());
        create_if_absent(self.store.as_ref(), self.call_time, &location).await
    }

    /// Counts stored objects newer than the restore point. An unknown point counts every object.
    pub async fn newer_objects(&self, point: Option<SystemTime>) -> Result<u64> {
        let root = self.root.prefix();
        let marks = self.root.marks_prefix();
        let staging = format!("{root}.writes/");
        self.pages(&root)
            .try_fold(0, |count, objects| {
                let newer = objects
                    .iter()
                    .filter(|object| {
                        !object.location.starts_with(&marks)
                            && !object.location.starts_with(&staging)
                            && point.is_none_or(|point| object.modified_at > point)
                    })
                    .count();
                ready(Ok(count + newer as u64))
            })
            .await
    }

    /// Runs only on a work process holding the restore mark lease.
    pub fn job(self, clock: Arc<dyn Clock>, interval: Duration) -> Arc<dyn Job> {
        Arc::new(MarkJob {
            marks: self,
            clock,
            interval,
        })
    }

    fn pages<'a>(&'a self, prefix: &'a str) -> BoxStream<'a, Result<Vec<BlobObject>>> {
        stream::try_unfold((true, None::<String>), move |(more, cursor)| async move {
            if !more {
                return Ok(None);
            }
            let page =
                timeout(self.call_time, self.store.list(prefix, cursor.as_deref())).await??;
            ensure!(
                page.cursor.is_none() || page.cursor != cursor,
                "blob listing cursor did not advance"
            );
            Ok(Some((page.objects, (page.cursor.is_some(), page.cursor))))
        })
        .boxed()
    }
}

/// Reads or opens the hold under the same row lock the mark job uses.
pub async fn check_restore(
    database: &Database,
    latest: Option<(i64, SystemTime)>,
    manual_id: Option<Uuid>,
) -> Result<Option<Uuid>> {
    Ok(database
        .write(async |tx| -> Result<_, DbErr> {
            let row = locked(tx).await?;
            let open = row.hold_id.filter(|_| row.released_at.is_none());
            let (seq, at) = latest.map_or((0, None), |(seq, at)| {
                (seq, Some(DateTimeUtc::from(at).fixed_offset()))
            });
            if let Some(id) = open.filter(|_| manual_id.is_some() || seq <= row.seen_seq) {
                return Ok(Some(id));
            }
            if open.is_none() && manual_id.is_none() && seq <= row.seq {
                return Ok(None);
            }
            let id = manual_id.unwrap_or_else(Uuid::now_v7);
            ActiveModel {
                id: Set(true),
                hold_id: Set(Some(id)),
                restore_point: Set(row.marked_at),
                seen_seq: Set(seq),
                seen_at: Set(at),
                released_at: Set(None),
                updated_at: Set(database_now(tx).await?),
                ..Default::default()
            }
            .update(tx)
            .await?;
            Ok(Some(id))
        })
        .await?)
}

/// Reads the currently open hold without changing it.
pub async fn current_restore(database: &Database) -> Result<Option<RestoreHold>> {
    let row = Entity::find_by_id(true)
        .one(database.connection())
        .await?
        .context("missing restore state")?;
    Ok(row
        .hold_id
        .filter(|_| row.released_at.is_none())
        .map(|id| RestoreHold {
            id,
            point: row.restore_point,
            newest_mark: row.seen_at,
        }))
}

/// Reads the release and file-retention timestamps from the singleton restore row.
pub async fn restore_window(connection: &impl ConnectionTrait) -> Result<RestoreWindow, DbErr> {
    let row = Entity::find_by_id(true)
        .one(connection)
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("restore state".into()))?;
    Ok(RestoreWindow {
        released_at: row.released_at,
        keep_until: row.keep_until,
    })
}

/// Reads the timestamp of the last completed restore release, if any.
pub async fn restore_released_at(
    connection: &impl ConnectionTrait,
) -> Result<Option<DateTimeWithTimeZone>, DbErr> {
    Ok(restore_window(connection).await?.released_at)
}

/// Reads the end of the post-restore file-retention window, if any.
pub async fn restore_keep_until(
    connection: &impl ConnectionTrait,
) -> Result<Option<DateTimeWithTimeZone>, DbErr> {
    Ok(restore_window(connection).await?.keep_until)
}

/// Verifies that `hold_id` is still the open hold inside an existing write transaction.
pub async fn require_open_hold(
    tx: &DatabaseTransaction,
    hold_id: Uuid,
) -> Result<(), ReleaseError> {
    let row = locked(tx).await?;
    if row.hold_id == Some(hold_id) && row.released_at.is_none() {
        Ok(())
    } else {
        Err(ReleaseError::HoldMismatch)
    }
}

/// Reconciles `latest` and `store_keep` under the hold lock before beginning release.
pub async fn begin_release(
    database: &Database,
    hold_id: Uuid,
    latest: Option<(i64, SystemTime)>,
    (now, keep_after): (SystemTime, Duration),
    store_keep: Option<DateTimeWithTimeZone>,
) -> Result<ReleasePlan, ReleaseError> {
    let now_at = to_tz(now);
    let candidate = to_tz(now + keep_after);
    // Return Ok(Err(new_id)) so the refreshed hold commits before returning HoldChanged.
    let outcome = map_release_err(
        database
            .write(
                async |tx| -> Result<Result<ReleasePlan, Uuid>, ReleaseError> {
                    let row = locked(tx).await?;
                    if row.hold_id != Some(hold_id) {
                        return Err(ReleaseError::HoldMismatch);
                    }
                    let keep_until = max_time(row.keep_until, store_keep);
                    if row.released_at.is_some() {
                        return Ok(Ok(ReleasePlan::AlreadyReleased {
                            seq: row.seq,
                            keep_until,
                        }));
                    }
                    let (seq, at) = latest.map_or((0, None), |(s, t)| (s, Some(to_tz(t))));
                    if seq > row.seen_seq {
                        let new_id = Uuid::now_v7();
                        ActiveModel {
                            id: Set(true),
                            hold_id: Set(Some(new_id)),
                            seen_seq: Set(seq),
                            seen_at: Set(at),
                            keep_until: Set(keep_until),
                            updated_at: Set(now_at),
                            ..Default::default()
                        }
                        .update(tx)
                        .await?;
                        return Ok(Err(new_id));
                    }
                    let keep_until = max_time(keep_until, Some(candidate)).unwrap_or(candidate);
                    ActiveModel {
                        id: Set(true),
                        keep_until: Set(Some(keep_until)),
                        updated_at: Set(now_at),
                        ..Default::default()
                    }
                    .update(tx)
                    .await?;
                    Ok(Ok(ReleasePlan::Proceed {
                        keep_until,
                        observed_seq: seq.max(row.seen_seq),
                    }))
                },
            )
            .await,
    )?;
    outcome.map_err(ReleaseError::HoldChanged)
}

/// Durably marks `hold_id` released using the lock-time clock and advances `seq` past observed marks.
pub async fn finish_release(
    database: &Database,
    hold_id: Uuid,
    (clock, keep_after): (&dyn Clock, Duration),
    (observed_seq, store_keep): (i64, Option<DateTimeWithTimeZone>),
) -> Result<(i64, DateTimeWithTimeZone), ReleaseError> {
    let durable = database
        .durable()
        .await
        .map_err(|error| ReleaseError::Database(DbErr::Custom(error.to_string())))?;
    map_release_err(
        durable
            .write(
                async |tx| -> Result<(i64, DateTimeWithTimeZone), ReleaseError> {
                    let row = locked(tx).await?;
                    if row.hold_id != Some(hold_id) {
                        return Err(ReleaseError::HoldMismatch);
                    }
                    let now = clock.now();
                    let now_at = to_tz(now);
                    let candidate = to_tz(now + keep_after);
                    let keep_until =
                        max_time(max_time(row.keep_until, store_keep), Some(candidate))
                            .unwrap_or(candidate);
                    if row.released_at.is_some() {
                        return Ok((
                            row.seq,
                            max_time(row.keep_until, store_keep).unwrap_or(candidate),
                        ));
                    }
                    let next_seq = row
                        .seq
                        .max(row.seen_seq)
                        .max(observed_seq)
                        .checked_add(1)
                        .ok_or_else(|| DbErr::Custom("restore mark sequence exhausted".into()))?;
                    ActiveModel {
                        id: Set(true),
                        seq: Set(next_seq),
                        marked_at: Set(Some(now_at)),
                        released_at: Set(Some(now_at)),
                        keep_until: Set(Some(keep_until)),
                        updated_at: Set(now_at),
                        ..Default::default()
                    }
                    .update(tx)
                    .await?;
                    Ok((next_seq, keep_until))
                },
            )
            .await,
    )
}

fn map_release_err<T>(result: Result<T, WriteError<ReleaseError>>) -> Result<T, ReleaseError> {
    match result {
        Ok(value) => Ok(value),
        Err(WriteError::Database(error)) => Err(ReleaseError::Database(error)),
        Err(WriteError::Operation(error)) => Err(error),
        Err(WriteError::Timeout(error)) => {
            Err(ReleaseError::Database(DbErr::Custom(error.to_string())))
        }
    }
}

/// Delays queued byte deletes due before `keep_until` in bounded writes.
pub async fn delay_queued_bytes(
    database: &Database,
    hold_id: Uuid,
    keep_until: DateTimeWithTimeZone,
    batch: u64,
) -> Result<u64, ReleaseError> {
    let mut delayed = 0_u64;
    for class in [PurgeClass::Hour, PurgeClass::Day] {
        loop {
            let changed = delay_bytes_batch(database, hold_id, class, keep_until, batch).await?;
            delayed = delayed.saturating_add(changed);
            if changed == 0 {
                break;
            }
        }
    }
    Ok(delayed)
}

async fn delay_bytes_batch(
    database: &Database,
    hold_id: Uuid,
    class: PurgeClass,
    keep_until: DateTimeWithTimeZone,
    batch: u64,
) -> Result<u64, ReleaseError> {
    map_release_err(
        database
            .write(async |tx| -> Result<u64, ReleaseError> {
                require_open_hold(tx, hold_id).await?;
                let ids: Vec<Uuid> = PurgeRows::find()
                    .select_only()
                    .column(P::Id)
                    .filter(P::Class.eq(class.as_str()))
                    .filter(P::DoneAt.is_null())
                    .filter(P::DueAt.lt(keep_until))
                    .filter(P::Cause.eq(BYTES))
                    .order_by_asc(P::DueAt)
                    .order_by_asc(P::Id)
                    .limit(batch)
                    .into_tuple()
                    .all(tx)
                    .await?;
                if ids.is_empty() {
                    return Ok(0);
                }
                let now = database_now(tx).await?;
                Ok(PurgeRows::update_many()
                    .col_expr(P::DueAt, keep_until.into())
                    .col_expr(P::UpdatedAt, now.into())
                    .filter(P::Id.is_in(ids))
                    .filter(P::DoneAt.is_null())
                    .filter(P::DueAt.lt(keep_until))
                    .exec(tx)
                    .await?
                    .rows_affected)
            })
            .await,
    )
}

/// Checks `history.advanced.restore_mark_every` for the mark job.
pub fn check_restore_mark_every(value: Option<&DurationText>, group: &mut Group<'_>) -> Duration {
    group
        .duration(
            "restore_mark_every",
            value,
            Duration::from_secs(10),
            Duration::from_secs(1)..=Duration::from_secs(5 * 60),
        )
        .value
}

/// Checks `files.advanced.keep_after_restore` for post-restore deletion delays.
pub fn check_keep_after_restore(value: Option<&DurationText>, group: &mut Group<'_>) -> Duration {
    group
        .duration(
            "keep_after_restore",
            value,
            DEFAULT_KEEP_AFTER_RESTORE,
            KEEP_AFTER_RESTORE_MIN..=KEEP_AFTER_RESTORE_MAX,
        )
        .value
}

async fn locked(tx: &DatabaseTransaction) -> Result<Model, DbErr> {
    Entity::find_by_id(true)
        .lock_exclusive()
        .one(tx)
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("restore state".into()))
}

fn mark_number(prefix: &str, location: &str) -> Option<i64> {
    let name = location.strip_prefix(prefix)?;
    // Fixed-width decimal names preserve sequence order in the store.
    if name.len() == 20 && name.bytes().all(|byte| byte.is_ascii_digit()) {
        return name.parse().ok();
    }
    None
}

fn keep_time(prefix: &str, location: &str) -> Option<SystemTime> {
    let name = location.strip_prefix(prefix)?.strip_prefix(KEEP_PREFIX)?;
    if name.len() == 20 && name.bytes().all(|byte| byte.is_ascii_digit()) {
        let millis: u64 = name.parse().ok()?;
        return Some(SystemTime::UNIX_EPOCH + Duration::from_millis(millis));
    }
    None
}

fn ceil_millis(time: SystemTime) -> u64 {
    let elapsed = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    let nanos = elapsed.subsec_nanos();
    let extra = u64::from(nanos % 1_000_000 != 0);
    elapsed
        .as_secs()
        .saturating_mul(1_000)
        .saturating_add(u64::from(nanos / 1_000_000))
        .saturating_add(extra)
}

async fn create_if_absent(
    store: &dyn BlobStore,
    call_time: Duration,
    location: &str,
) -> Result<()> {
    match timeout(call_time, store.create(location, Bytes::new())).await? {
        Ok(()) | Err(StorageError::AlreadyExists(_)) => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn to_tz(time: SystemTime) -> DateTimeWithTimeZone {
    DateTimeUtc::from(time).fixed_offset()
}

fn max_time(
    left: Option<DateTimeWithTimeZone>,
    right: Option<DateTimeWithTimeZone>,
) -> Option<DateTimeWithTimeZone> {
    match (left, right) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

#[derive(Clone)]
struct MarkJob {
    marks: RestoreMarks,
    clock: Arc<dyn Clock>,
    interval: Duration,
}

impl Job for MarkJob {
    fn key(&self) -> &str {
        "storage.restore_mark"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(RESTORE_MARK_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let job = self.clone();
        let tick_context = context.clone();
        async move {
            every(context, job.interval, async move || {
                let context = tick_context.clone();
                let job = job.clone();
                job.tick(&context).await
            })
            .await
        }
        .boxed()
    }
}

impl MarkJob {
    async fn tick(&self, context: &JobContext) -> Result<()> {
        let Some(seq) = context
            .step(advance(context.database(), self.clock.now()))
            .await?
        else {
            return Ok(());
        };
        let marks = &self.marks;
        let prefix = marks.root.marks_prefix();
        let location = format!("{prefix}{seq:020}");
        let create = marks.store.create(&location, Default::default());
        context.step(timeout(marks.call_time, create)).await??;
        let mut pages = marks.pages(&prefix);
        while !context.is_stopping() {
            let Some(objects) = context.step(pages.try_next()).await? else {
                break;
            };
            for object in objects {
                if context.is_stopping() {
                    return Ok(());
                }
                if mark_number(&prefix, &object.location).is_some_and(|older| older < seq) {
                    let delete = marks.store.delete(&object.location);
                    context.step(timeout(marks.call_time, delete)).await??;
                }
            }
        }
        Ok(())
    }
}

async fn advance(database: &Database, now: SystemTime) -> Result<Option<i64>> {
    Ok(database
        .durable()
        .await?
        .write(async |tx| -> Result<_, DbErr> {
            let row = locked(tx).await?;
            if row.hold_id.is_some() && row.released_at.is_none() {
                return Ok(None);
            }
            let seq = row
                .seq
                .checked_add(1)
                .ok_or_else(|| DbErr::Custom("restore mark sequence exhausted".into()))?;
            let now = DateTimeUtc::from(now).fixed_offset();
            ActiveModel {
                id: Set(true),
                seq: Set(seq),
                marked_at: Set(Some(now)),
                updated_at: Set(now),
                ..Default::default()
            }
            .update(tx)
            .await?;
            Ok(Some(seq))
        })
        .await?)
}
