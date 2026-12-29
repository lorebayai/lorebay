use std::future::ready;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, ensure};
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_config::{DurationText, Group};
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode};
use lorebay_types::Clock;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, EntityTrait, QuerySelect, Set};
use tokio::time::{MissedTickBehavior, interval, timeout};
use uuid::Uuid;

use crate::entity::restore_state::{ActiveModel, Entity, Model};
use crate::{BlobObject, BlobStore, Root};

const RESTORE_MARK_LEASE: LeaseKey = LeaseKey::new(26);

/// The database and store times observed when a restore hold opened.
#[derive(Debug)]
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
        let mut latest = None;
        self.visit(&prefix, |object| {
            if let Some(seq) = mark_number(&prefix, &object.location) {
                latest = latest.max(Some((seq, object.modified_at)));
            }
            ready(Ok(())).boxed()
        })
        .await?;
        Ok(latest)
    }

    /// Counts stored objects newer than the restore point. An unknown point counts every object.
    pub async fn newer_objects(&self, point: Option<SystemTime>) -> Result<u64> {
        let mut count = 0;
        let marks = self.root.marks_prefix();
        self.visit(&self.root.prefix(), |object| {
            if !object.location.starts_with(&marks)
                && point.is_none_or(|point| object.modified_at > point)
            {
                count += 1;
            }
            ready(Ok(())).boxed()
        })
        .await?;
        Ok(count)
    }

    /// Runs only on a work process holding the restore mark lease.
    pub fn job(self, clock: Arc<dyn Clock>, interval: Duration) -> Arc<dyn Job> {
        Arc::new(MarkJob {
            marks: self,
            clock,
            interval,
        })
    }

    async fn visit<'a>(
        &'a self,
        prefix: &str,
        mut visit: impl FnMut(BlobObject) -> BoxFuture<'a, Result<()>> + Send,
    ) -> Result<()> {
        let mut cursor = None;
        loop {
            let page =
                timeout(self.call_time, self.store.list(prefix, cursor.as_deref())).await??;
            for object in page.objects {
                visit(object).await?;
            }
            if page.cursor.is_none() {
                return Ok(());
            }
            ensure!(page.cursor != cursor, "blob listing cursor did not advance");
            cursor = page.cursor;
        }
    }

    async fn publish(&self, seq: i64) -> Result<()> {
        let prefix = self.root.marks_prefix();
        let location = format!("{prefix}{seq:020}");
        timeout(
            self.call_time,
            self.store.create(&location, Default::default()),
        )
        .await??;
        self.visit(&prefix, |object| {
            let older = mark_number(&prefix, &object.location).is_some_and(|older| older < seq);
            async move {
                if older {
                    timeout(self.call_time, self.store.delete(&object.location)).await??;
                }
                Ok(())
            }
            .boxed()
        })
        .await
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

/// Checks `history.advanced.restore_mark_every` for the mark job.
pub fn check_restore_mark_every(value: Option<&DurationText>, group: &mut Group<'_>) -> Duration {
    group
        .duration(
            "restore_mark_every",
            value,
            Duration::from_secs(10),
            Duration::from_secs(1)..=Duration::from_secs(60),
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
        async move {
            let mut ticks = interval(self.interval);
            ticks.set_missed_tick_behavior(MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    biased;
                    () = context.stopped() => return Ok(()),
                    _ = ticks.tick() => {},
                }
                let seq = context
                    .step(advance(context.database(), self.clock.now()))
                    .await?;
                if let Some(seq) = seq {
                    context.step(self.marks.publish(seq)).await?;
                }
            }
        }
        .boxed()
    }
}

async fn advance(database: &Database, now: SystemTime) -> Result<Option<i64>> {
    Ok(database
        .write(async |tx| -> Result<_, DbErr> {
            let row = locked(tx).await?;
            if row.hold_id.is_some() && row.released_at.is_none() {
                return Ok(None);
            }
            let seq = row
                .seq
                .checked_add(1)
                .ok_or_else(|| DbErr::Custom("restore mark sequence exhausted".into()))?;
            ActiveModel {
                id: Set(true),
                seq: Set(seq),
                marked_at: Set(Some(DateTimeUtc::from(now).fixed_offset())),
                ..Default::default()
            }
            .update(tx)
            .await?;
            Ok(Some(seq))
        })
        .await?)
}
