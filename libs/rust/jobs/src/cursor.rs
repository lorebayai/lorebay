use chrono::{DateTime, Utc};
use sea_orm::sea_query::OnConflict;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, EntityTrait, QuerySelect, Set};

use crate::entity::job_cursor;

/// A sweep's saved place, as its last committed step left it.
pub async fn load_job_cursor(
    connection: &impl ConnectionTrait,
    name: &str,
) -> Result<Option<String>, DbErr> {
    job_cursor::Entity::find_by_id(name)
        .select_only()
        .column(job_cursor::Column::Position)
        .into_tuple()
        .one(connection)
        .await
}

/// Saves the place in the step's own transaction, so it commits with the step's work.
pub async fn save_job_cursor(
    transaction: &DatabaseTransaction,
    name: &str,
    position: &str,
    now: DateTime<Utc>,
) -> Result<(), DbErr> {
    let now = now.fixed_offset();
    job_cursor::Entity::insert(job_cursor::ActiveModel {
        name: Set(name.to_owned()),
        position: Set(position.to_owned()),
        created_at: Set(now),
        updated_at: Set(now),
    })
    .on_conflict(
        OnConflict::column(job_cursor::Column::Name)
            .update_columns([job_cursor::Column::Position, job_cursor::Column::UpdatedAt])
            .to_owned(),
    )
    .exec_without_returning(transaction)
    .await?;
    Ok(())
}
