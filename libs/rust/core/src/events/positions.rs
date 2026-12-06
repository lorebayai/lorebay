use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{DateTime, FixedOffset, Utc};
use lorebay_database::{Database, WriteError};
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, LockType, OnConflict, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbBackend,
    DbErr, EntityTrait, QueryFilter, QuerySelect, Set, Unchanged,
};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::entity::consumer_position::{ActiveModel, Column, Entity, Model};
use super::entity::{event, parked_event};
use super::{
    ChangeConsumer, EventError, HandlerVersion, LogHandler, Start, backfill_position, head_position,
};

/// The advisory lock class of the event retention lock; its second key is 1.
pub const EVENT_LOCK_CLASS: i32 = 0x6576_6e74;

/// A place in log order, by transaction ID and append sequence, with a zero transaction ID on SQLite.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    Eq,
    Hash,
    Ord,
    PartialEq,
    PartialOrd,
    Deserialize,
    Serialize,
    TypedBuilder,
)]
#[builder(field_defaults(setter(into)))]
pub struct Position {
    pub xid: i64,
    pub seq: i64,
}

impl Position {
    /// Before every event.
    pub const START: Self = Self { xid: 0, seq: 0 };
}

// TODO(#354): call at server start, before the roles start.
/// Saves each missing log consumer's first position under the retention lock.
pub async fn register_positions(
    database: &Database,
    consumers: &[Arc<dyn ChangeConsumer>],
) -> Result<(), EventError> {
    let mut starts = BTreeMap::new();
    for consumer in consumers {
        if let Some(handler) = consumer.after_commit() {
            starts
                .entry(consumer.name())
                .or_insert_with(|| handler.start());
        }
    }
    if starts.is_empty() {
        return Ok(());
    }

    let now = Utc::now().fixed_offset();
    database
        .write(async |transaction| {
            lock_retention(transaction).await?;
            let backfill = if starts.values().any(|mode| *mode == Start::Backfill) {
                backfill_position(transaction).await?
            } else {
                Position::START
            };
            let head = if starts.values().any(|mode| *mode == Start::Head) {
                head_position(transaction).await?
            } else {
                Position::START
            };
            let rows = starts.into_iter().map(|(name, start)| {
                let position = match start {
                    Start::Backfill => backfill,
                    Start::Head => head,
                };
                initial_position(name, position, now)
            });
            Entity::insert_many(rows)
                .on_conflict(OnConflict::column(Column::Consumer).do_nothing().to_owned())
                .exec_without_returning(transaction)
                .await?;
            Ok(())
        })
        .await
        .map_err(event_write_error)
}

/// Returns the consumer instance's applied position, or `None` when it has no saved position.
pub async fn applied_position<C: ConnectionTrait>(
    db: &C,
    consumer: &str,
) -> Result<Option<Position>, DbErr> {
    Ok(Entity::find_by_id(consumer)
        .one(db)
        .await?
        .map(|row| Position {
            xid: row.position_xid,
            seq: row.position_seq,
        }))
}

/// Returns the position of the event the consumer instance has partly applied, or `None` when it is between
/// events or has no saved position. A cursor whose event is missing is `RecordNotFound`.
pub async fn partial_position<C: ConnectionTrait>(
    db: &C,
    consumer: &str,
) -> Result<Option<Position>, DbErr> {
    let Some(id) = Entity::find_by_id(consumer)
        .one(db)
        .await?
        .and_then(|row| row.fan_out_event_id)
    else {
        return Ok(None);
    };
    let (xid, seq) = event::Entity::find()
        .select_only()
        .columns([event::Column::Xid, event::Column::Seq])
        .filter(event::Column::Id.eq(id))
        .into_tuple::<(i64, i64)>()
        .one(db)
        .await?
        .ok_or_else(|| {
            DbErr::RecordNotFound(format!("the partly applied event {id} is missing"))
        })?;
    Ok(Some(Position { xid, seq }))
}

/// Fences the consumer instance for good and returns whether it had a saved position.
pub async fn retire_position(
    transaction: &DatabaseTransaction,
    consumer: &str,
    now: DateTime<Utc>,
) -> Result<bool, DbErr> {
    // A raised epoch refuses the running holder's next commit; the version makes every later take step aside.
    let updated = Entity::update_many()
        .filter(Column::Consumer.eq(consumer))
        .col_expr(Column::Epoch, Expr::col(Column::Epoch).add(1))
        .col_expr(Column::HandlerVersion, Expr::val(i32::MAX))
        .col_expr(Column::HostHandlerVersion, Expr::val(i32::MAX))
        .col_expr(Column::UpdatedAt, Expr::val(now.fixed_offset()))
        .exec(transaction)
        .await?;
    Ok(updated.rows_affected > 0)
}

/// Deletes the consumer instance's parked events and its saved position.
pub async fn remove_position(
    transaction: &DatabaseTransaction,
    consumer: &str,
) -> Result<(), DbErr> {
    parked_event::Entity::delete_many()
        .filter(parked_event::Column::Consumer.eq(consumer))
        .exec(transaction)
        .await?;
    Entity::delete_many()
        .filter(Column::Consumer.eq(consumer))
        .exec(transaction)
        .await?;
    Ok(())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Progress {
    pub position: Position,
    pub fan_out: Option<(Uuid, Uuid)>,
}

#[derive(Debug)]
pub(super) struct Taken {
    pub consumer: String,
    pub epoch: i64,
    pub applied: Progress,
    pub published: Progress,
}

impl From<Model> for Taken {
    fn from(row: Model) -> Self {
        Self {
            consumer: row.consumer,
            epoch: row.epoch,
            applied: Progress {
                position: Position {
                    xid: row.position_xid,
                    seq: row.position_seq,
                },
                fan_out: row.fan_out_event_id.zip(row.fan_out_recipient_id),
            },
            published: Progress {
                position: Position {
                    xid: row.published_xid,
                    seq: row.published_seq,
                },
                fan_out: row
                    .published_fan_out_event_id
                    .zip(row.published_fan_out_recipient_id),
            },
        }
    }
}

pub(super) async fn take(
    database: &Database,
    name: &str,
    handler: &dyn LogHandler,
    now: DateTime<Utc>,
) -> Result<Option<Taken>, EventError> {
    let version = handler.handler_version();
    database
        .write(async |transaction| {
            let mut query = Entity::find_by_id(name);
            if transaction.get_database_backend() == DbBackend::Postgres {
                query = query.lock(LockType::NoKeyUpdate);
            }
            let row = query
                .one(transaction)
                .await?
                .ok_or_else(|| EventError::Unregistered {
                    consumer: name.to_owned(),
                })?;
            let stored = HandlerVersion {
                library: row.handler_version,
                host: row.host_handler_version,
            };
            if stored > version {
                return Ok(None);
            }

            let next_epoch = row
                .epoch
                .checked_add(1)
                .ok_or_else(|| DbErr::Custom("consumer epoch exhausted".into()))?;
            let row = ActiveModel {
                consumer: Unchanged(row.consumer),
                epoch: Set(next_epoch),
                handler_version: Set(version.library),
                host_handler_version: Set(version.host),
                updated_at: Set(now.fixed_offset()),
                ..Default::default()
            }
            .update(transaction)
            .await?;
            Ok(Some(Taken::from(row)))
        })
        .await
        .map_err(event_write_error)
}

pub(super) async fn holds_position(
    connection: &impl ConnectionTrait,
    taken: &Taken,
) -> Result<bool, DbErr> {
    let epoch = Entity::find_by_id(taken.consumer.as_str())
        .select_only()
        .column(Column::Epoch)
        .into_tuple::<i64>()
        .one(connection)
        .await?;
    Ok(epoch == Some(taken.epoch))
}

pub(super) async fn advance(
    transaction: &DatabaseTransaction,
    taken: &Taken,
    to: Progress,
    now: DateTime<Utc>,
) -> Result<(), EventError> {
    let updated = Entity::update_many()
        .filter(applied_at(taken))
        .col_expr(Column::PositionXid, Expr::val(to.position.xid))
        .col_expr(Column::PositionSeq, Expr::val(to.position.seq))
        .col_expr(
            Column::FanOutEventId,
            Expr::val(to.fan_out.map(|(event, _)| event)),
        )
        .col_expr(
            Column::FanOutRecipientId,
            Expr::val(to.fan_out.map(|(_, recipient)| recipient)),
        )
        .col_expr(Column::UpdatedAt, Expr::val(now.fixed_offset()))
        .exec(transaction)
        .await?;
    ensure_held(updated.rows_affected, &taken.consumer)
}

pub(super) async fn fence(
    transaction: &DatabaseTransaction,
    taken: &Taken,
    now: DateTime<Utc>,
) -> Result<(), EventError> {
    let updated = Entity::update_many()
        .filter(applied_at(taken))
        .col_expr(Column::UpdatedAt, Expr::val(now.fixed_offset()))
        .exec(transaction)
        .await?;
    ensure_held(updated.rows_affected, &taken.consumer)
}

pub(super) async fn publish_position(database: &Database, taken: &Taken) -> Result<(), EventError> {
    database
        .write(async |transaction| {
            let through = taken.applied;
            let (old_event, old_recipient) = unzip_fan_out(taken.published.fan_out);
            let (event, recipient) = unzip_fan_out(through.fan_out);
            let updated = Entity::update_many()
                .filter(applied_at(taken))
                .filter(Column::PublishedXid.eq(taken.published.position.xid))
                .filter(Column::PublishedSeq.eq(taken.published.position.seq))
                .filter(nullable_uuid(Column::PublishedFanOutEventId, old_event))
                .filter(nullable_uuid(
                    Column::PublishedFanOutRecipientId,
                    old_recipient,
                ))
                .col_expr(Column::PublishedXid, Expr::val(through.position.xid))
                .col_expr(Column::PublishedSeq, Expr::val(through.position.seq))
                .col_expr(Column::PublishedFanOutEventId, Expr::val(event))
                .col_expr(Column::PublishedFanOutRecipientId, Expr::val(recipient))
                .exec(transaction)
                .await?;
            ensure_held(updated.rows_affected, &taken.consumer)
        })
        .await
        .map_err(event_write_error)
}

pub(super) async fn lock_retention(transaction: &DatabaseTransaction) -> Result<(), DbErr> {
    if transaction.get_database_backend() == DbBackend::Postgres {
        let lock = Func::cust(Alias::new("pg_advisory_xact_lock"))
            .arg(EVENT_LOCK_CLASS)
            .arg(1_i32);
        transaction
            .execute(&Query::select().expr(lock).to_owned())
            .await?;
    }
    // SQLite runs one write at a time, so its writes already exclude each other.
    Ok(())
}

pub(super) fn ensure_held(rows: u64, consumer: &str) -> Result<(), EventError> {
    if rows == 0 {
        return Err(EventError::Deposed {
            consumer: consumer.to_owned(),
        });
    }
    Ok(())
}

pub(super) fn nullable_uuid(column: impl ColumnTrait, value: Option<Uuid>) -> Expr {
    match value {
        Some(id) => column.eq(id),
        None => column.is_null(),
    }
}

pub(super) fn event_write_error(error: WriteError<EventError>) -> EventError {
    match error {
        WriteError::Database(error) => error.into(),
        WriteError::Operation(error) => error,
        WriteError::Timeout(_) => DbErr::Custom(error.to_string()).into(),
    }
}

fn initial_position(name: &str, position: Position, now: DateTime<FixedOffset>) -> ActiveModel {
    ActiveModel {
        consumer: Set(name.to_owned()),
        position_xid: Set(position.xid),
        position_seq: Set(position.seq),
        published_xid: Set(position.xid),
        published_seq: Set(position.seq),
        epoch: Set(0),
        handler_version: Set(0),
        host_handler_version: Set(0),
        fan_out_event_id: Set(None),
        fan_out_recipient_id: Set(None),
        published_fan_out_event_id: Set(None),
        published_fan_out_recipient_id: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
}

fn applied_at(taken: &Taken) -> Condition {
    let (event, recipient) = unzip_fan_out(taken.applied.fan_out);
    Condition::all()
        .add(Column::Consumer.eq(&taken.consumer))
        .add(Column::Epoch.eq(taken.epoch))
        .add(Column::PositionXid.eq(taken.applied.position.xid))
        .add(Column::PositionSeq.eq(taken.applied.position.seq))
        .add(nullable_uuid(Column::FanOutEventId, event))
        .add(nullable_uuid(Column::FanOutRecipientId, recipient))
}

fn unzip_fan_out(fan_out: Option<(Uuid, Uuid)>) -> (Option<Uuid>, Option<Uuid>) {
    match fan_out {
        Some((event, recipient)) => (Some(event), Some(recipient)),
        None => (None, None),
    }
}
