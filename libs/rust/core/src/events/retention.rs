use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow};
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
use uuid::Uuid;

use super::log::committed_prefix;
use super::positions::lock_retention;
use super::{MOMENT_HOLD, Position, delete_moment_facts};
use crate::Settings;
use crate::entity::{
    consumer_position::{Column as ConsumerColumn, Entity as ConsumerPosition},
    event::{Column as EventColumn, Entity as Events},
    moment_fact::{Column as FactColumn, Entity as MomentFacts},
    parked_event::{Column as ParkedColumn, Entity as ParkedEvents},
};

/// The library lease for the event retention job.
pub const EVENT_RETENTION_LEASE: LeaseKey = LeaseKey::new(8);

/// Deletes events older than `history.changes`, from the `Settings` among the job's parts, strictly
/// behind applied, published, and pending parked progress, with the moment facts no hold keeps.
/// A hold ends by `Settings::audit_kept`; see [`MOMENT_HOLD`].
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
        let Some(settings) = context.parts().get::<Settings>() else {
            return Box::pin(async { Err(anyhow!("event retention needs core Settings")) });
        };
        Box::pin(every(context, RETENTION_INTERVAL, async move || {
            let tick_context = tick_context.clone();
            let clock = clock.clone();
            sweep(&tick_context, &*clock, &settings).await
        }))
    }
}

enum SweepProgress {
    Complete { blocked_by: Option<String> },
    More,
}

async fn sweep(context: &JobContext, clock: &dyn Clock, settings: &Settings) -> Result<()> {
    let now = DateTime::<Utc>::from(clock.now());
    let cutoff = now
        .checked_sub_signed(TimeDelta::from_std(settings.changes_kept)?)
        .context("event retention cutoff is outside the timestamp range")?
        .fixed_offset();
    // A hold before this has had its moment `audit_kept` ago.
    let held_before = now
        .checked_add_signed(
            TimeDelta::from_std(MOMENT_HOLD)? - TimeDelta::from_std(settings.audit_kept)?,
        )
        .context("moment hold cutoff is outside the timestamp range")?
        .fixed_offset();
    let database = context.database();
    while !context.is_stopping() {
        let progress =
            context
                .step(database.write(async |transaction| {
                    delete_batch(transaction, cutoff, held_before).await
                }))
                .await?;
        if let SweepProgress::Complete { blocked_by } = progress {
            if let Some(consumer) = blocked_by {
                error!(
                    consumer,
                    "the event retention floor is older than history.changes"
                );
            }
            break;
        }
    }
    Ok(())
}

async fn delete_batch(
    transaction: &DatabaseTransaction,
    cutoff: DateTime<FixedOffset>,
    held_before: DateTime<FixedOffset>,
) -> Result<SweepProgress, DbErr> {
    // A new consumer's first position and this run never cross: both take the event retention lock.
    lock_retention(transaction).await?;
    let floor = retention_floor(transaction).await?;
    let (seqs, mut fact_ids) = expired_event_batch(
        transaction,
        cutoff,
        held_before,
        floor.as_ref().map(|(_, at)| *at),
    )
    .await?;
    let released = released_fact_ids(transaction, held_before).await?;
    let facts = released.len() as u64;
    fact_ids.extend(released);
    delete_moment_facts(transaction, &fact_ids).await?;
    let events = if seqs.is_empty() {
        0
    } else {
        Events::delete_many()
            .filter(EventColumn::Seq.is_in(seqs))
            .exec(transaction)
            .await?
            .rows_affected
    };
    let parked = delete_completed_parks(transaction, cutoff).await?;
    if events == RETENTION_BATCH || parked == RETENTION_BATCH || facts == RETENTION_BATCH {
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

async fn expired_event_batch(
    transaction: &DatabaseTransaction,
    cutoff: DateTime<FixedOffset>,
    held_before: DateTime<FixedOffset>,
    floor: Option<Position>,
) -> Result<(Vec<i64>, Vec<Uuid>), DbErr> {
    let mut expired = expired_events(transaction, cutoff);
    if let Some(at) = floor {
        expired = expired.filter(behind(at));
    }
    let batch = expired
        .column(EventColumn::Id)
        .order_by_asc(EventColumn::Xid)
        .order_by_asc(EventColumn::Seq)
        .limit(RETENTION_BATCH)
        .into_tuple::<(i64, Uuid)>()
        .all(transaction)
        .await?;
    let (seqs, ids): (Vec<_>, Vec<_>) = batch.into_iter().unzip();
    if seqs.is_empty() {
        return Ok((seqs, Vec::new()));
    }
    let release_ids = MomentFacts::find()
        .select_only()
        .column(FactColumn::EventId)
        .filter(FactColumn::EventId.is_in(ids))
        .filter(unheld(held_before))
        .into_tuple::<Uuid>()
        .all(transaction)
        .await?;
    Ok((seqs, release_ids))
}

async fn released_fact_ids(
    transaction: &DatabaseTransaction,
    held_before: DateTime<FixedOffset>,
) -> Result<Vec<Uuid>, DbErr> {
    let event_remains = Query::select()
        .expr(Expr::val(1))
        .from(Events)
        .and_where(Expr::col((Events, EventColumn::Id)).equals((MomentFacts, FactColumn::EventId)))
        .take();
    let batch = MomentFacts::find()
        .select_only()
        .column(FactColumn::EventId)
        .filter(FactColumn::HeldUntil.lt(held_before))
        .filter(Expr::exists(event_remains).not())
        .limit(RETENTION_BATCH);
    batch.into_tuple::<Uuid>().all(transaction).await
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

fn unheld(held_before: DateTime<FixedOffset>) -> Condition {
    Condition::any()
        .add(FactColumn::HeldUntil.is_null())
        .add(FactColumn::HeldUntil.lt(held_before))
}
