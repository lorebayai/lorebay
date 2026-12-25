use std::cmp::{Ordering, min};
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use chrono::{DateTime, FixedOffset, Utc};
use sea_orm::sea_query::{
    Alias, Expr, ExprTrait, Func, FunctionCall, Order, Query, SelectStatement,
};
use sea_orm::{
    ColumnTrait, Condition, ConnectionTrait, DatabaseTransaction, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use serde_json::{from_value, to_value};
use uuid::Uuid;

use super::{ChangeConsumer, Event, EventError, EventScopes, EventWake, Position};
use crate::entity::event::{Column, Entity, Model};

/// Appends events in the write's transaction and runs every in-write consumer on them.
#[derive(Clone)]
pub struct EventLog {
    consumers: Arc<[Arc<dyn ChangeConsumer>]>,
    wake: EventWake,
}

impl EventLog {
    pub fn new(consumers: Vec<Arc<dyn ChangeConsumer>>, wake: EventWake) -> Self {
        Self {
            consumers: consumers.into(),
            wake,
        }
    }

    /// Records events, then delivers assigned positions, stored timestamps, and ascending unique recipients to in-write consumers.
    /// Each event must name exactly one tenant or account. Propagate any error to roll back the enclosing write.
    pub async fn append(
        &self,
        transaction: &DatabaseTransaction,
        events: &[Event],
    ) -> Result<(), EventError> {
        if events.is_empty() {
            return Ok(());
        }

        let mut events = events.to_vec();
        for event in &mut events {
            event.recipients.sort_unstable();
            event.recipients.dedup();
        }
        let inserted = insert_events(transaction, &events).await?;
        for event in &mut events {
            let &(position, occurred_at) = inserted.get(&event.id).ok_or_else(|| {
                DbErr::RecordNotFound(format!("append returned no row for event {}", event.id))
            })?;
            event.position = position;
            event.occurred_at = occurred_at;
        }

        for consumer in &*self.consumers {
            consumer
                .in_write(transaction, &events)
                .await
                .map_err(|source| EventError::InWrite {
                    consumer: consumer.name().to_owned(),
                    source,
                })?;
        }
        self.wake.mark();
        Ok(())
    }
}

impl TryFrom<Model> for Event {
    type Error = EventError;

    fn try_from(model: Model) -> Result<Self, Self::Error> {
        Ok(Self {
            id: model.id,
            kind: model.kind,
            schema_version: model.schema_version,
            operation: model.operation,
            position: Position {
                xid: model.xid,
                seq: model.seq,
            },
            occurred_at: model.occurred_at.with_timezone(&Utc),
            tenant_id: model.tenant_id,
            account_id: model.account_id,
            actor: model.actor.map(from_value).transpose()?,
            refs: from_value(model.refs)?,
            deleted_space: None,
            states: model.states.map(from_value).transpose()?,
            recipients: from_value(model.recipients)?,
            metadata: from_value(model.metadata)?,
        })
    }
}

/// Up to `limit` events after `after`, from the committed prefix, in position order.
/// Use the read pool or a transaction with no pending event appends.
pub async fn read_events(
    connection: &impl ConnectionTrait,
    after: Position,
    limit: u64,
) -> Result<Vec<Event>, EventError> {
    let backend = connection.get_database_backend();
    Entity::find()
        .filter(committed_prefix(backend))
        .filter(after_position(backend, after))
        .order_by_asc(Column::Xid)
        .order_by_asc(Column::Seq)
        .limit(min(limit, MAX_SQL_LIMIT))
        .all(connection)
        .await?
        .into_iter()
        .map(Event::try_from)
        .collect()
}

/// The last position of the committed prefix, or `Position::START` when it holds none.
/// Use the read pool or a transaction with no pending event appends.
pub async fn head_position(connection: &impl ConnectionTrait) -> Result<Position, EventError> {
    Ok(edge_position(connection, Order::Desc)
        .await?
        .unwrap_or(Position::START))
}

/// The position just before the oldest retained event in the committed prefix, or `Position::START`.
/// Use the read pool or a transaction with no pending event appends.
pub async fn backfill_position(connection: &impl ConnectionTrait) -> Result<Position, EventError> {
    Ok(edge_position(connection, Order::Asc).await?.map_or(
        Position::START,
        |Position { xid, seq }| Position { xid, seq: seq - 1 },
    ))
}

/// Reads the distinct tenant and optional space pairs in `(after, through]` from the committed prefix.
/// The read answers within 200 ms for any range, naming at most `limit` scopes, capped at 1,000.
/// [`EventScopes::TooMany`] calls for an all-stream resync if the scope limit or event candidate budget is exceeded.
/// Use the read pool or a transaction with no pending event appends.
pub async fn event_scopes(
    connection: &impl ConnectionTrait,
    after: Position,
    through: Position,
    limit: u64,
) -> Result<EventScopes, EventError> {
    let backend = connection.get_database_backend();
    let candidates = Entity::find()
        .select_only()
        .columns([Column::TenantId, Column::SpaceId])
        .filter(committed_prefix(backend))
        .filter(after_position(backend, after))
        .filter(through_position(backend, through))
        .order_by_asc(Column::Xid)
        .order_by_asc(Column::Seq)
        .limit(SCOPE_CANDIDATE_BUDGET as u64 + 1)
        .into_tuple::<(Option<Uuid>, Option<Uuid>)>()
        .all(connection)
        .await?;
    if candidates.len() > SCOPE_CANDIDATE_BUDGET {
        return Ok(EventScopes::TooMany);
    }
    let scopes: BTreeSet<_> = candidates
        .into_iter()
        .filter_map(|(tenant, space)| tenant.map(|tenant| (tenant, space)))
        .collect();
    if scopes.len() as u64 > min(limit, MAX_EVENT_SCOPES) {
        Ok(EventScopes::TooMany)
    } else {
        Ok(EventScopes::Named(scopes.into_iter().collect()))
    }
}

pub(crate) async fn outline_event_id(
    tx: &impl ConnectionTrait,
    at: Position,
) -> Result<Option<Uuid>, DbErr> {
    Entity::find()
        .select_only()
        .column(Column::Id)
        .filter(Column::Xid.eq(at.xid))
        .filter(Column::Seq.eq(at.seq))
        .into_tuple()
        .one(tx)
        .await
}

pub(crate) async fn event_by_id(
    tx: &impl ConnectionTrait,
    id: Uuid,
) -> Result<Option<Event>, EventError> {
    Entity::find()
        .filter(Column::Id.eq(id))
        .one(tx)
        .await?
        .map(Event::try_from)
        .transpose()
}

pub(crate) async fn tenant_head_event(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
) -> Result<Option<(Position, Uuid)>, DbErr> {
    let stmt = Query::select()
        .columns([Column::Xid, Column::Seq, Column::Id])
        .from(Entity)
        .and_where(Expr::col(Column::TenantId).eq(tenant_id))
        .order_by(Column::Xid, Order::Desc)
        .order_by(Column::Seq, Order::Desc)
        .limit(1)
        .to_owned();
    tx.query_one(&stmt)
        .await?
        .map(|row| {
            Ok((
                Position {
                    xid: row.try_get_by_index(0)?,
                    seq: row.try_get_by_index(1)?,
                },
                row.try_get_by_index(2)?,
            ))
        })
        .transpose()
}

pub(crate) async fn tenant_max_seq(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
) -> Result<Option<i64>, DbErr> {
    let stmt = Query::select()
        .column(Column::Seq)
        .from(Entity)
        .and_where(Expr::col(Column::TenantId).eq(tenant_id))
        .order_by(Column::Seq, Order::Desc)
        .limit(1)
        .to_owned();
    tx.query_one(&stmt)
        .await?
        .map(|row| row.try_get_by_index(0))
        .transpose()
}

pub(crate) async fn tenant_events_since(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    after_xid: i64,
    after_seq: i64,
    limit: u64,
) -> Result<Vec<Event>, EventError> {
    let backend = tx.get_database_backend();
    let range = if backend == DbBackend::Sqlite {
        Condition::all()
            .add(Column::Xid.eq(0_i64))
            .add(Column::Seq.gt(after_seq))
    } else {
        Condition::any()
            .add(Column::Xid.gt(after_xid))
            .add(Column::Seq.gt(after_seq))
    };
    Entity::find()
        .filter(Column::TenantId.eq(tenant_id))
        .filter(range)
        .order_by_asc(Column::Xid)
        .order_by_asc(Column::Seq)
        .limit(min(limit, MAX_SQL_LIMIT))
        .all(tx)
        .await?
        .into_iter()
        .map(Event::try_from)
        .collect()
}

pub(crate) async fn events_in_seq_window(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    space_id: Uuid,
    min_seq: i64,
    max_seq: i64,
) -> Result<Vec<(i64, i64, Uuid)>, DbErr> {
    if tx.get_database_backend() != DbBackend::Postgres || max_seq <= 0 {
        return Ok(Vec::new());
    }
    Entity::find()
        .select_only()
        .columns([Column::Xid, Column::Seq, Column::Id])
        .filter(Column::Seq.gte(min_seq))
        .filter(Column::Seq.lte(max_seq))
        .filter(Column::TenantId.eq(tenant_id))
        .filter(
            Condition::any()
                .add(Column::SpaceId.is_null())
                .add(Column::SpaceId.eq(space_id)),
        )
        .order_by_asc(Column::Seq)
        .into_tuple()
        .all(tx)
        .await
}

pub(super) const MAX_EVENT_SCOPES: u64 = 1_000;

pub(super) async fn events_by_id(
    connection: &impl ConnectionTrait,
    ids: impl IntoIterator<Item = Uuid>,
) -> Result<Vec<Event>, EventError> {
    Entity::find()
        .filter(committed_prefix(connection.get_database_backend()))
        .filter(Column::Id.is_in(ids))
        .all(connection)
        .await?
        .into_iter()
        .map(Event::try_from)
        .collect()
}

pub(crate) fn committed_prefix(backend: DbBackend) -> Condition {
    let condition = Condition::all();
    if backend == DbBackend::Postgres {
        // Transactions older than the snapshot's xmin have all ended, so no event can land behind this cut.
        let xmin = Func::cust(Alias::new("pg_snapshot_xmin"))
            .arg(Func::cust(Alias::new("pg_current_snapshot")));
        condition.add(Expr::col(Column::Xid).lt(bigint_xid(xmin)))
    } else {
        condition
    }
}

// Both databases bind LIMIT as a signed 64-bit integer.
const MAX_SQL_LIMIT: u64 = i64::MAX as u64;
// Cap source rows before filtering or deduplication so every range has bounded work.
const SCOPE_CANDIDATE_BUDGET: usize = 4_096;

async fn insert_events(
    transaction: &DatabaseTransaction,
    events: &[Event],
) -> Result<HashMap<Uuid, (Position, DateTime<Utc>)>, EventError> {
    let mut insert = Query::insert();
    insert
        .into_table(Entity)
        .columns([
            Column::Id,
            Column::Xid,
            Column::Kind,
            Column::SchemaVersion,
            Column::Operation,
            Column::TenantId,
            Column::AccountId,
            Column::SpaceId,
            Column::Actor,
            Column::Refs,
            Column::States,
            Column::Recipients,
            Column::Metadata,
            Column::OccurredAt,
        ])
        .returning(Query::returning().columns([
            Column::Id,
            Column::Xid,
            Column::Seq,
            Column::OccurredAt,
        ]));
    let xid = if transaction.get_database_backend() == DbBackend::Postgres {
        bigint_xid(Func::cust(Alias::new("pg_current_xact_id")))
    } else {
        Expr::val(0_i64)
    };
    for event in events {
        insert
            .values(event_values(event, xid.clone())?)
            .map_err(|error| DbErr::Custom(error.to_string()))?;
    }
    transaction
        .query_all(&insert)
        .await?
        .iter()
        .map(|row| {
            let position = Position {
                xid: row.try_get_by_index(1)?,
                seq: row.try_get_by_index(2)?,
            };
            let occurred_at = row
                .try_get_by_index::<DateTime<FixedOffset>>(3)?
                .with_timezone(&Utc);
            Ok((row.try_get_by_index(0)?, (position, occurred_at)))
        })
        .collect()
}

fn event_values(event: &Event, xid: Expr) -> Result<[Expr; 14], EventError> {
    Ok([
        Expr::val(event.id),
        xid,
        Expr::val(&event.kind),
        Expr::val(event.schema_version),
        Expr::val(&event.operation),
        Expr::val(event.tenant_id),
        Expr::val(event.account_id),
        Expr::val(event.refs.space_id),
        Expr::val(event.actor.as_ref().map(to_value).transpose()?),
        Expr::val(to_value(&event.refs)?),
        Expr::val(event.states.as_ref().map(to_value).transpose()?),
        Expr::val(to_value(&event.recipients)?),
        Expr::val(to_value(&event.metadata)?),
        Expr::val(event.occurred_at.fixed_offset()),
    ])
}

fn bigint_xid(xid: FunctionCall) -> Expr {
    // xid8 has no cast to bigint; text bridges it.
    let text = Func::cast_as(xid, Alias::new("text"));
    Func::cast_as(text, Alias::new("bigint")).into()
}

fn after_position(backend: DbBackend, after: Position) -> Expr {
    if backend == DbBackend::Sqlite {
        // SQLite's fixed transaction coordinate lets the index seek directly to the sequence.
        return match after.xid.cmp(&0) {
            Ordering::Less => Column::Xid.eq(0_i64),
            Ordering::Equal => Column::Xid.eq(0_i64).and(Column::Seq.gt(after.seq)),
            Ordering::Greater => Expr::val(false),
        };
    }
    position_columns().gt(position_values(after))
}

fn through_position(backend: DbBackend, through: Position) -> Expr {
    if backend == DbBackend::Sqlite {
        return match through.xid.cmp(&0) {
            Ordering::Less => Expr::val(false),
            Ordering::Equal => Column::Xid.eq(0_i64).and(Column::Seq.lte(through.seq)),
            Ordering::Greater => Column::Xid.eq(0_i64),
        };
    }
    position_columns().lte(position_values(through))
}

fn position_columns() -> Expr {
    Expr::tuple([Expr::col(Column::Xid), Expr::col(Column::Seq)])
}

fn position_values(position: Position) -> Expr {
    Expr::tuple([Expr::val(position.xid), Expr::val(position.seq)])
}

async fn edge_position(
    connection: &impl ConnectionTrait,
    order: Order,
) -> Result<Option<Position>, DbErr> {
    connection
        .query_one(&prefix_edge(connection.get_database_backend(), order))
        .await?
        .map(|row| {
            Ok(Position {
                xid: row.try_get_by_index(0)?,
                seq: row.try_get_by_index(1)?,
            })
        })
        .transpose()
}

pub(crate) fn prefix_edge(backend: DbBackend, order: Order) -> SelectStatement {
    Query::select()
        .columns([Column::Xid, Column::Seq])
        .from(Entity)
        .cond_where(committed_prefix(backend))
        .order_by(Column::Xid, order.clone())
        .order_by(Column::Seq, order)
        .limit(1)
        .to_owned()
}
