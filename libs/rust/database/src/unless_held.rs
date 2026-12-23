use sea_orm::sea_query::{LockBehavior, LockType};
use sea_orm::{ConnectionTrait, DbBackend, DbErr, EntityTrait, QuerySelect, Select};

/// The row `query` finds, locked for a write; none when there is none or another transaction holds it.
/// SQLite has no row locks, so there the row is only read.
pub async fn one_unless_held<E: EntityTrait>(
    connection: &impl ConnectionTrait,
    query: Select<E>,
) -> Result<Option<E::Model>, DbErr> {
    if connection.get_database_backend() == DbBackend::Postgres {
        query.lock_with_behavior(LockType::NoKeyUpdate, LockBehavior::SkipLocked)
    } else {
        query
    }
    .one(connection)
    .await
}
