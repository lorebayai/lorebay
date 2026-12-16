use std::collections::{BTreeMap, BTreeSet};

use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect};
use uuid::Uuid;

use super::Position;
use crate::entity::{consumer_position, event, parked_event};

/// Reads position metadata, including the caller's own appends before commit.
pub async fn event_positions_in(
    connection: &impl ConnectionTrait,
    ids: &[Uuid],
) -> Result<BTreeMap<Uuid, Position>, DbErr> {
    let ids = ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let mut positions = BTreeMap::new();
    for batch in ids.chunks(PROGRESS_BATCH) {
        let rows = event::Entity::find()
            .select_only()
            .columns([event::Column::Id, event::Column::Xid, event::Column::Seq])
            .filter(event::Column::Id.is_in(batch.iter().copied()))
            .into_tuple::<(Uuid, i64, i64)>()
            .all(connection)
            .await?;
        positions.extend(
            rows.into_iter()
                .map(|(id, xid, seq)| (id, Position { xid, seq })),
        );
    }
    Ok(positions)
}

/// Identifies fully applied events from retained position evidence, excluding partial and unapplied parked events.
pub async fn applied_event_ids_in(
    connection: &impl ConnectionTrait,
    consumer: &str,
    positions: &BTreeMap<Uuid, Position>,
) -> Result<BTreeSet<Uuid>, DbErr> {
    let Some(saved) = consumer_position::Entity::find_by_id(consumer)
        .one(connection)
        .await?
    else {
        return Ok(BTreeSet::new());
    };
    let applied = Position {
        xid: saved.position_xid,
        seq: saved.position_seq,
    };
    let mut ids = positions
        .iter()
        .filter(|(id, position)| **position <= applied && Some(**id) != saved.fan_out_event_id)
        .map(|(id, _)| *id)
        .collect::<BTreeSet<_>>();
    let candidates = ids.iter().copied().collect::<Vec<_>>();
    for batch in candidates.chunks(PROGRESS_BATCH) {
        let parked = parked_event::Entity::find()
            .select_only()
            .column(parked_event::Column::EventId)
            .filter(parked_event::Column::Consumer.eq(consumer))
            .filter(parked_event::Column::AppliedAt.is_null())
            .filter(parked_event::Column::EventId.is_in(batch.iter().copied()))
            .into_tuple::<Uuid>()
            .all(connection)
            .await?;
        for id in parked {
            ids.remove(&id);
        }
    }
    Ok(ids)
}

const PROGRESS_BATCH: usize = 500;
