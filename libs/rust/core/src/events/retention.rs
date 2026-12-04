use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_jobs::{
    Job, JobContext, LeaseKey, ProcessRole, RETENTION_BATCH, RETENTION_INTERVAL, RunMode, every,
};
use lorebay_types::Clock;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Order, Query, SelectStatement, UnionType};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, QueryTrait, Select,
};
use tracing::error;

use super::Position;
use super::entity::{
    consumer_position::{Column as ConsumerColumn, Entity as ConsumerPosition},
    event::{Column as EventColumn, Entity as Events},
    parked_event::{Column as ParkedColumn, Entity as ParkedEvents},
};
use super::log::committed_prefix;
use super::positions::lock_retention;

/// Events are kept at least this long, the Inbox's window.
pub const EVENT_RETENTION: Duration = Duration::from_secs(90 * 24 * 3_600);
/// The library lease for the event retention job.
pub const EVENT_RETENTION_LEASE: LeaseKey = LeaseKey::new(8);

/// Deletes old events strictly behind applied, published, and pending parked progress.
pub struct EventRetentionJob {
    clock: Arc<dyn Clock>,
}

impl EventRetentionJob {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

impl Debug for EventRetentionJob {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("EventRetentionJob")
            .finish_non_exhaustive()
    }
}

impl Job for EventRetentionJob {
    fn key(&self) -> &str {
        "event_retention"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(EVENT_RETENTION_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick_context = context.clone();
        let clock = self.clock.clone();
        Box::pin(every(context, RETENTION_INTERVAL, async move || {
            let tick_context = tick_context.clone();
            let clock = clock.clone();
            sweep(&tick_context, &*clock).await
        }))
    }
}

enum SweepProgress {
    Complete { blocked_by: Option<String> },
    More,
}

async fn sweep(context: &JobContext, clock: &dyn Clock) -> Result<()> {
    let cutoff = DateTime::<Utc>::from(clock.now())
        .checked_sub_signed(TimeDelta::from_std(EVENT_RETENTION)?)
        .context("event retention cutoff is outside the timestamp range")?
        .fixed_offset();
    let database = context.database();
    while !context.is_stopping() {
        let progress = context
            .step(database.write(async |transaction| delete_batch(transaction, cutoff).await))
            .await?;
        if let SweepProgress::Complete { blocked_by } = progress {
            if let Some(consumer) = blocked_by {
                error!(consumer, "the event retention floor is 90 days behind");
            }
            break;
        }
    }
    Ok(())
}

async fn delete_batch(
    transaction: &DatabaseTransaction,
    cutoff: DateTime<FixedOffset>,
) -> Result<SweepProgress, DbErr> {
    // A new consumer's first position and this run never cross: both take the event retention lock.
    lock_retention(transaction).await?;
    let floor = retention_floor(transaction).await?;
    let events = delete_events(transaction, cutoff, floor.as_ref().map(|(_, at)| *at)).await?;
    let parked = delete_completed_parks(transaction, cutoff).await?;
    if events == RETENTION_BATCH || parked == RETENTION_BATCH {
        return Ok(SweepProgress::More);
    }

    let mut blocked_by = None;
    if let Some((consumer, at)) = floor {
        let blocked = expired_events(transaction, cutoff)
            .filter(behind(at).not())
            .limit(1)
            .into_tuple::<i64>()
            .one(transaction)
            .await?;
        if blocked.is_some() {
            blocked_by = Some(consumer);
        }
    }
    Ok(SweepProgress::Complete { blocked_by })
}

async fn retention_floor(
    transaction: &DatabaseTransaction,
) -> Result<Option<(String, Position)>, DbErr> {
    let mut applied =
        checkpoint_candidate(ConsumerColumn::PositionXid, ConsumerColumn::PositionSeq);
    let published =
        checkpoint_candidate(ConsumerColumn::PublishedXid, ConsumerColumn::PublishedSeq);
    let parked = floor_candidate(
        Query::select()
            .column(ParkedColumn::Consumer)
            .columns([ParkedColumn::Xid, ParkedColumn::Seq])
            .from(ParkedEvents)
            .cond_where(
                Condition::any()
                    .add(ParkedColumn::AppliedAt.is_null())
                    .add(ParkedColumn::PublishedAt.is_null()),
            )
            .take(),
    );
    // A single snapshot sees both the park and the progress change that committed it.
    let query = applied
        .union(UnionType::All, published)
        .union(UnionType::All, parked)
        .order_by(EventColumn::Xid, Order::Asc)
        .order_by(EventColumn::Seq, Order::Asc)
        .order_by(ConsumerColumn::Consumer, Order::Asc)
        .limit(1)
        .take();
    transaction
        .query_one(&query)
        .await?
        .map(|row| {
            Ok((
                row.try_get_by_index(0)?,
                Position {
                    xid: row.try_get_by_index(1)?,
                    seq: row.try_get_by_index(2)?,
                },
            ))
        })
        .transpose()
}

fn checkpoint_candidate(xid: ConsumerColumn, seq: ConsumerColumn) -> SelectStatement {
    floor_candidate(
        Query::select()
            .column(ConsumerColumn::Consumer)
            .expr_as(Expr::col(xid), EventColumn::Xid)
            .expr_as(Expr::col(seq), EventColumn::Seq)
            .from(ConsumerPosition)
            .take(),
    )
}

fn floor_candidate(mut query: SelectStatement) -> SelectStatement {
    query
        .order_by(EventColumn::Xid, Order::Asc)
        .order_by(EventColumn::Seq, Order::Asc)
        .order_by(ConsumerColumn::Consumer, Order::Asc)
        .limit(1);
    Query::select()
        .column(ConsumerColumn::Consumer)
        .columns([EventColumn::Xid, EventColumn::Seq])
        .from_subquery(query, Alias::new("candidate"))
        .take()
}

async fn delete_events(
    transaction: &DatabaseTransaction,
    cutoff: DateTime<FixedOffset>,
    floor: Option<Position>,
) -> Result<u64, DbErr> {
    let mut expired = expired_events(transaction, cutoff);
    if let Some(at) = floor {
        expired = expired.filter(behind(at));
    }
    let batch = expired
        .order_by_asc(EventColumn::Xid)
        .order_by_asc(EventColumn::Seq)
        .limit(RETENTION_BATCH);
    let deleted = Events::delete_many()
        .filter(EventColumn::Seq.in_subquery(batch.into_query()))
        .exec(transaction)
        .await?;
    Ok(deleted.rows_affected)
}

async fn delete_completed_parks(
    transaction: &DatabaseTransaction,
    cutoff: DateTime<FixedOffset>,
) -> Result<u64, DbErr> {
    let batch = ParkedEvents::find()
        .select_only()
        .columns([ParkedColumn::Consumer, ParkedColumn::EventId])
        .filter(ParkedColumn::AppliedAt.lt(cutoff))
        .filter(ParkedColumn::PublishedAt.is_not_null())
        .order_by_asc(ParkedColumn::AppliedAt)
        .order_by_asc(ParkedColumn::Consumer)
        .order_by_asc(ParkedColumn::EventId)
        .limit(RETENTION_BATCH);
    let key = Expr::tuple([
        Expr::col(ParkedColumn::Consumer),
        Expr::col(ParkedColumn::EventId),
    ]);
    let deleted = ParkedEvents::delete_many()
        .filter(key.in_subquery(batch.into_query()))
        .exec(transaction)
        .await?;
    Ok(deleted.rows_affected)
}

fn expired_events(
    transaction: &DatabaseTransaction,
    cutoff: DateTime<FixedOffset>,
) -> Select<Events> {
    Events::find()
        .select_only()
        .column(EventColumn::Seq)
        .filter(committed_prefix(transaction.get_database_backend()))
        .filter(EventColumn::OccurredAt.lt(cutoff))
}

fn behind(at: Position) -> Condition {
    Condition::any().add(EventColumn::Xid.lt(at.xid)).add(
        Condition::all()
            .add(EventColumn::Xid.eq(at.xid))
            .add(EventColumn::Seq.lt(at.seq)),
    )
}
