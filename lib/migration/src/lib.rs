#[cfg(feature = "entity-generation")]
pub use entity_database::{
    check_entity_schema, connect_entity_database, open_entity_database,
    require_empty_entity_database,
};
pub use migration::Migrator;

#[cfg(feature = "entity-generation")]
mod entity_database;
mod migration;
