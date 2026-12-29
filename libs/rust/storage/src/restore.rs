use std::future::ready;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, ensure};
use futures_util::{
    FutureExt, StreamExt, TryStreamExt,
    future::BoxFuture,
    stream::{self, BoxStream},
};
use lorebay_config::{DurationText, Group};
use lorebay_database::Database;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, EntityTrait, QuerySelect, Set};
use tokio::time::timeout;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::restore_state::{ActiveModel, Entity, Model};
use crate::erasure::database_now;
use crate::{BlobObject, BlobStore, Root};

const RESTORE_MARK_LEASE: LeaseKey = LeaseKey::new(26);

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
