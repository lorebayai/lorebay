use std::time::SystemTime;

use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, OnConflict};
use sea_orm::{ColumnTrait, ConnectionTrait, EntityTrait, QueryFilter, Set};
use uuid::Uuid;

use super::{database_error, database_time};
use crate::entity::purge_rows::{ActiveModel, Column, Entity};
use crate::{Location, PurgeClass, StorageError};

/// Before writing bytes, records their durable cleanup obligation at the caller's due time.
pub async fn record_bytes<C: ConnectionTrait>(
    tx: &C,
    location: &Location,
    class: PurgeClass,
    due_at: SystemTime,
) -> Result<(), StorageError> {
    record_location(tx, location.as_str(), class, due_at).await
}

/// Inside a save, takes a location only if its bytes row has never been claimed; absence returns false.
pub async fn take_bytes<C: ConnectionTrait>(
    tx: &C,
    location: &Location,
) -> Result<bool, StorageError> {
    let result = Entity::delete_many()
        .filter(Column::Location.eq(location.as_str()))
        .filter(Column::Cause.eq("bytes"))
        .filter(Column::Claim.is_null())
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(result.rows_affected == 1)
}

pub(super) fn new_row(now: DateTimeWithTimeZone) -> ActiveModel {
    ActiveModel {
        id: Set(Uuid::now_v7()),
        scope_kind: Set("location".to_owned()),
        scope_id: Set(None),
        parent_id: Set(None),
        class: Set("hour".to_owned()),
        location: Set(None),
        key_from: Set(None),
        key_to: Set(None),
        function: Set(None),
        cause: Set("bytes".to_owned()),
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

async fn record_location<C: ConnectionTrait>(
    tx: &C,
    location: &str,
    class: PurgeClass,
    due_at: SystemTime,
) -> Result<(), StorageError> {
    let mut row = new_row(database_time(tx).await?);
    row.location = Set(Some(location.to_owned()));
    row.class = Set(class.as_str().to_owned());
    row.due_at = Set(DateTimeUtc::from(due_at).into());
    Entity::insert(row)
        .on_conflict(
            // SQLite matches a partial unique index only against a literal conflict predicate.
            OnConflict::column(Column::Location)
                .target_and_where(Expr::col(Column::Cause).eq(Expr::Constant("bytes".into())))
                .do_nothing()
                .to_owned(),
        )
        .try_insert()
        .exec(tx)
        .await
        .map_err(database_error)?;
    Ok(())
}
