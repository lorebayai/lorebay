#[cfg(feature = "entity-generation")]
pub use entity_database::{
    check_entity_schema, connect_entity_database, require_empty_entity_database,
};
pub use migration::Migrator;

/// Postgres transaction-scoped advisory key shared by schema migration callers.
pub const MIGRATION_LOCK: i64 = 0x6c6f7265626179;

#[cfg(feature = "entity-generation")]
mod entity_database;
mod migration;
