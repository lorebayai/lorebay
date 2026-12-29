use std::collections::HashSet;
use std::slice;
use std::time::SystemTime;

use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set};
use uuid::Uuid;

use super::{BYTES, LOCATION, database_error, database_time};
use crate::entity::purge_rows::{ActiveModel, Column, Entity};
use crate::{Location, PurgeClass, StorageError, restore_keep_until};

/// Commit before writing bytes; a save locks its scopes and calls `take_bytes` in one write.
/// `due_at` is compared with the database's clock.
pub async fn record_bytes<C: ConnectionTrait>(
    tx: &C,
    location: &Location,
    class: PurgeClass,
    due_at: SystemTime,
) -> Result<(), StorageError> {
    let now = database_time(tx).await?;
    record_bytes_many(tx, slice::from_ref(location), class, due_at, now).await
}

/// Queues a batch of byte locations using the write's database timestamp.
pub async fn record_bytes_many<C: ConnectionTrait>(
    tx: &C,
    locations: &[Location],
    class: PurgeClass,
    due_at: SystemTime,
    now: DateTimeWithTimeZone,
) -> Result<(), StorageError> {
    queue_bytes(tx, locations, class, (due_at, now), false).await
}

/// Queues erased locations now, including locations already reserved for an upload.
pub async fn queue_erased_bytes<C: ConnectionTrait>(
    tx: &C,
    locations: &[Location],
    class: PurgeClass,
    now: DateTimeWithTimeZone,
) -> Result<(), StorageError> {
    queue_bytes(tx, locations, class, (now.into(), now), true).await
}

async fn queue_bytes<C: ConnectionTrait>(
    tx: &C,
    locations: &[Location],
    class: PurgeClass,
    (due_at, now): (SystemTime, DateTimeWithTimeZone),
    expedite: bool,
) -> Result<(), StorageError> {
    if locations.is_empty() {
        return Ok(());
    }
    let mut seen = HashSet::new();
    let keep_until = restore_keep_until(tx).await.map_err(database_error)?;
    let due_at: DateTimeWithTimeZone = DateTimeUtc::from(due_at).into();
    // Keep any active restore retention deadline across re-queues and expedite updates.
    let due_at = keep_until
        .filter(|until| *until > now && *until > due_at)
        .unwrap_or(due_at);
    let rows = locations
        .iter()
        .map(Location::as_str)
        .filter(|location| seen.insert(*location))
        .map(|location| {
            let mut row = new_row(now);
            row.location = Set(Some(location.to_owned()));
            row.class = Set(class.as_str().to_owned());
            row.due_at = Set(due_at);
            row
        });
    let mut conflict = OnConflict::column(Column::Location);
    // SQLite matches a partial unique index only against a literal conflict predicate.
    conflict.target_and_where(Expr::col(Column::Cause).eq(Expr::Constant(BYTES.into())));
    if expedite {
        conflict
            .update_columns([Column::Class, Column::DueAt, Column::UpdatedAt])
            .action_and_where(Expr::col((Entity, Column::DueAt)).gt(due_at));
    } else {
        conflict.do_nothing();
    }
    Entity::insert_many(rows)
        .on_conflict(conflict)
        .try_insert()
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(())
}

/// After `lock_scope_for_publish`, takes an unclaimed bytes row in the save's write; absence returns false.
pub async fn take_bytes<C: ConnectionTrait>(
    tx: &C,
    location: &Location,
) -> Result<bool, StorageError> {
    let result = Entity::delete_many()
        .filter(Column::Location.eq(location.as_str()))
        .filter(Column::Cause.eq(BYTES))
        .filter(Column::Claim.is_null())
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(result.rows_affected == 1)
}

pub(super) fn new_row(now: DateTimeWithTimeZone) -> ActiveModel {
    ActiveModel {
        id: Set(Uuid::now_v7()),
        scope_kind: Set(LOCATION.to_owned()),
        scope_id: Set(None),
        parent_id: Set(None),
        class: Set(PurgeClass::Hour.as_str().to_owned()),
        location: Set(None),
        key_from: Set(None),
        key_to: Set(None),
        function: Set(None),
        cause: Set(BYTES.to_owned()),
        tombstone_id: Set(None),
        due_at: Set(now),
        claim: Set(None),
        claimed_until: Set(None),
        attempts: Set(0),
        progress: Set(None),
        done_at: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    }
}
