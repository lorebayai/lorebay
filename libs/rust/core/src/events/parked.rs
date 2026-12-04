use std::collections::HashMap;
use std::slice::from_ref;

use anyhow::Result;
use chrono::{DateTime, Utc};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect, Set,
};
use tracing::error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::entity::parked_event::{ActiveModel, Column, Entity, Model};
use super::job::{ConsumerRun, StepError, apply_part, failure_code};
use super::log::events_by_id;
use super::positions::{
    Progress, Taken, advance, ensure_held, event_write_error, fence, nullable_uuid,
};
use super::{Applied, Event, EventError, Position};

/// An event a consumer could not apply, including its last failure code and replay status.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ParkedEvent {
    pub consumer: String,
    pub event_id: Uuid,
    pub position: Position,
    pub schema_version: i16,
    pub error: String,
    pub attempts: i32,
    pub parked_at: DateTime<Utc>,
    pub applied_at: Option<DateTime<Utc>>,
}

/// Returns the consumer's parked events, including completed replays, in log order.
pub async fn parked_events(
    connection: &impl ConnectionTrait,
    consumer: &str,
) -> Result<Vec<ParkedEvent>, EventError> {
    Ok(Entity::find()
        .filter(Column::Consumer.eq(consumer))
        .order_by_asc(Column::Xid)
        .order_by_asc(Column::Seq)
        .all(connection)
        .await?
        .into_iter()
        .map(ParkedEvent::from)
        .collect())
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct Parking {
    at: Position,
    pub event_id: Uuid,
    schema_version: i16,
    pub code: String,
    attempts: i32,
    now: DateTime<Utc>,
}

impl Parking {
    pub fn for_event(event: &Event, code: String, attempts: i32, now: DateTime<Utc>) -> Self {
        Self {
            at: event.position,
            event_id: event.id,
            schema_version: event.schema_version,
            code,
            attempts,
            now,
        }
    }

    fn row(&self, taken: &Taken) -> ActiveModel {
        ActiveModel {
            consumer: Set(taken.consumer.clone()),
            event_id: Set(self.event_id),
            xid: Set(self.at.xid),
            seq: Set(self.at.seq),
            schema_version: Set(self.schema_version),
            error: Set(self.code.clone()),
            attempts: Set(self.attempts),
            last_recipient_id: Set(recipient_for(taken.applied, self.event_id)),
            published_recipient_id: Set(recipient_for(taken.published, self.event_id)),
            parked_at: Set(self.now.fixed_offset()),
            applied_at: Set(None),
            published_at: Set(None),
            updated_at: Set(self.now.fixed_offset()),
        }
    }
}

pub(super) async fn park(
    transaction: &DatabaseTransaction,
    taken: &Taken,
    parking: &Parking,
) -> Result<Progress, EventError> {
    record_parking(transaction, taken, from_ref(parking)).await?;
    let progress = Progress {
        position: parking.at,
        fan_out: None,
    };
    advance(transaction, taken, progress, parking.now).await?;
    Ok(progress)
}

pub(super) async fn record_parking(
    transaction: &DatabaseTransaction,
    taken: &Taken,
    parking: &[Parking],
) -> Result<(), EventError> {
    if !parking.is_empty() {
        Entity::insert_many(parking.iter().map(|parking| parking.row(taken)))
            .on_conflict(
                OnConflict::columns([Column::Consumer, Column::EventId])
                    .do_nothing()
                    .to_owned(),
            )
            .exec_without_returning(transaction)
            .await?;
    }
    Ok(())
}

pub(super) async fn replay_parked(run: &ConsumerRun<'_>, taken: &Taken) -> Result<()> {
    let context = run.context;
    let connection = context.database().connection();
    let mut after = None;
    while !context.is_stopping() {
        let page = context
            .step(replay_page(connection, &taken.consumer, after))
            .await?;
        let events = context
            .step(events_by_id(
                connection,
                page.iter().map(|row| row.event_id),
            ))
            .await?;
        let events: HashMap<_, _> = events.into_iter().map(|event| (event.id, event)).collect();
        let short = page.len() as u64 != REPLAY_PAGE;
        for row in page {
            if context.is_stopping() {
                return Ok(());
            }
            after = Some(Position {
                xid: row.xid,
                seq: row.seq,
            });
            if let Some(event) = events.get(&row.event_id) {
                replay_event(run, taken, row, event).await?;
            } else {
                error!(consumer = taken.consumer, event_id = %row.event_id, "parked event is missing from the log");
            }
        }
        if short {
            break;
        }
    }
    Ok(())
}

const REPLAY_PAGE: u64 = 100;

impl From<Model> for ParkedEvent {
    fn from(row: Model) -> Self {
        Self {
            consumer: row.consumer,
            event_id: row.event_id,
            position: Position {
                xid: row.xid,
                seq: row.seq,
            },
            schema_version: row.schema_version,
            error: row.error,
            attempts: row.attempts,
            parked_at: row.parked_at.with_timezone(&Utc),
            applied_at: row.applied_at.map(|time| time.with_timezone(&Utc)),
        }
    }
}

async fn replay_page(
    connection: &impl ConnectionTrait,
    consumer: &str,
    after: Option<Position>,
) -> Result<Vec<Model>, EventError> {
    let mut query = Entity::find()
        .filter(Column::Consumer.eq(consumer))
        .filter(
            Condition::any()
                .add(Column::AppliedAt.is_null())
                .add(Column::PublishedAt.is_null()),
        )
        .order_by_asc(Column::Xid)
        .order_by_asc(Column::Seq)
        .limit(REPLAY_PAGE);
    if let Some(after) = after {
        query = query.filter(
            Condition::any().add(Column::Xid.gt(after.xid)).add(
                Condition::all()
                    .add(Column::Xid.eq(after.xid))
                    .add(Column::Seq.gt(after.seq)),
            ),
        );
    }
    Ok(query.all(connection).await?)
}

async fn replay_event(
    run: &ConsumerRun<'_>,
    taken: &Taken,
    mut row: Model,
    event: &Event,
) -> Result<()> {
    let context = run.context;
    let database = context.database();
    if has_publication_gap(&row) {
        context
            .step(run.handler.resync(database, from_ref(event)))
            .await?;
        if !context.is_stopping() {
            acknowledge(run, taken, &mut row).await?;
        }
    }
    if !run
        .handler
        .versions(&event.kind)
        .is_some_and(|versions| versions.contains(&row.schema_version))
        || row.applied_at.is_some()
        || context.is_stopping()
    {
        return Ok(());
    }

    let read = match run.read(from_ref(event)).await {
        Ok(read) => read,
        Err(StepError::Handler(error)) => return record_failure(run, taken, &row, &error).await,
        Err(StepError::Runtime(error)) => return Err(error),
    };
    while row.applied_at.is_none() && !context.is_stopping() {
        let now = run.now();
        let was_published = !has_publication_gap(&row);
        let write = database.write(async |transaction| {
            let applied = apply_part(
                run.handler,
                transaction,
                event,
                &read,
                row.last_recipient_id,
            )
            .await?;
            replay_progress(transaction, taken, &row, &applied, now).await?;
            Ok(applied)
        });
        let applied = match context.step(write).await.map_err(StepError::from_write) {
            Ok(applied) => applied,
            Err(StepError::Handler(error)) => {
                return record_failure(run, taken, &row, &error).await;
            }
            Err(StepError::Runtime(error)) => return Err(error),
        };
        match applied {
            Applied::Done => row.applied_at = Some(now.fixed_offset()),
            Applied::Part { last_recipient } => row.last_recipient_id = Some(last_recipient),
        }
        publish_replay(run, taken, &mut row, event, was_published).await?;
    }
    Ok(())
}

async fn publish_replay(
    run: &ConsumerRun<'_>,
    taken: &Taken,
    row: &mut Model,
    event: &Event,
    was_published: bool,
) -> Result<()> {
    let context = run.context;
    if let Err(error) = context
        .step(run.handler.committed(context.database(), from_ref(event)))
        .await
    {
        error!(consumer = taken.consumer, event_id = %event.id, %error, "replay publication failed");
    } else if was_published && !context.is_stopping() {
        acknowledge(run, taken, row).await?;
    }
    Ok(())
}

async fn replay_progress(
    transaction: &DatabaseTransaction,
    taken: &Taken,
    row: &Model,
    applied: &Applied,
    now: DateTime<Utc>,
) -> Result<(), EventError> {
    let update = Entity::update_many()
        .filter(parked_progress(row))
        .col_expr(Column::UpdatedAt, Expr::val(now.fixed_offset()));
    let update = match *applied {
        Applied::Done => update.col_expr(Column::AppliedAt, Expr::val(now.fixed_offset())),
        Applied::Part { last_recipient } => {
            update.col_expr(Column::LastRecipientId, Expr::val(last_recipient))
        }
    };
    let updated = update.exec(transaction).await?;
    ensure_held(updated.rows_affected, &taken.consumer)?;
    fence(transaction, taken, now).await
}

async fn acknowledge(run: &ConsumerRun<'_>, taken: &Taken, row: &mut Model) -> Result<()> {
    let context = run.context;
    let now = run.now();
    context
        .step(context.database().write(async |transaction| {
            let updated = Entity::update_many()
                .filter(parked_progress(row))
                .col_expr(
                    Column::PublishedRecipientId,
                    Expr::val(row.last_recipient_id),
                )
                .col_expr(Column::PublishedAt, Expr::val(row.applied_at))
                .col_expr(Column::UpdatedAt, Expr::val(now.fixed_offset()))
                .exec(transaction)
                .await?;
            ensure_held(updated.rows_affected, &taken.consumer)?;
            fence(transaction, taken, now).await
        }))
        .await
        .map_err(event_write_error)?;
    row.published_recipient_id = row.last_recipient_id;
    row.published_at = row.applied_at;
    Ok(())
}

async fn record_failure(
    run: &ConsumerRun<'_>,
    taken: &Taken,
    row: &Model,
    error: &anyhow::Error,
) -> Result<()> {
    let context = run.context;
    if context.is_stopping() {
        return Ok(());
    }
    let code = failure_code(error);
    let now = run.now();
    context
        .step(context.database().write(async |transaction| {
            let updated = Entity::update_many()
                .filter(parked_progress(row))
                .col_expr(Column::Attempts, Expr::val(row.attempts.saturating_add(1)))
                .col_expr(Column::Error, Expr::val(&code))
                .col_expr(Column::UpdatedAt, Expr::val(now.fixed_offset()))
                .exec(transaction)
                .await?;
            ensure_held(updated.rows_affected, &taken.consumer)?;
            fence(transaction, taken, now).await
        }))
        .await
        .map_err(event_write_error)?;
    error!(consumer = taken.consumer, event_id = %row.event_id, code, "parked event replay failed");
    Ok(())
}

fn parked_progress(row: &Model) -> Condition {
    // Completion markers only transition from absent to present.
    let applied = if row.applied_at.is_some() {
        Column::AppliedAt.is_not_null()
    } else {
        Column::AppliedAt.is_null()
    };
    let published = if row.published_at.is_some() {
        Column::PublishedAt.is_not_null()
    } else {
        Column::PublishedAt.is_null()
    };
    Condition::all()
        .add(Column::Consumer.eq(&row.consumer))
        .add(Column::EventId.eq(row.event_id))
        .add(Column::Attempts.eq(row.attempts))
        .add(nullable_uuid(
            Column::LastRecipientId,
            row.last_recipient_id,
        ))
        .add(nullable_uuid(
            Column::PublishedRecipientId,
            row.published_recipient_id,
        ))
        .add(applied)
        .add(published)
}

fn has_publication_gap(row: &Model) -> bool {
    row.last_recipient_id != row.published_recipient_id
        || row.applied_at.is_some() != row.published_at.is_some()
}

fn recipient_for(progress: Progress, event_id: Uuid) -> Option<Uuid> {
    progress
        .fan_out
        .filter(|(event, _)| *event == event_id)
        .map(|(_, recipient)| recipient)
}
