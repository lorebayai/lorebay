use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, text, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
};
use sea_orm_migration::sea_orm::DbBackend;

use super::identifiers::*;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(knowledge(manager.get_database_backend()))
            .await?;
        Ok(())
    }
}

fn knowledge(backend: DbBackend) -> TableCreateStatement {
    let mut name_key = text(SpaceKnowledge::NameKey);
    if backend == DbBackend::Postgres {
        name_key.extra("COLLATE \"C\"");
    }
    Table::create()
        .table(SpaceKnowledge::Table)
        .col(uuid(SpaceKnowledge::Id).primary_key())
        .col(uuid(SpaceKnowledge::SpaceId))
        .col(big_integer(SpaceKnowledge::Number))
        .col(text(SpaceKnowledge::Name))
        .col(name_key)
        .col(big_integer(SpaceKnowledge::LatestVersion))
        .col(timestamp_with_time_zone_null(SpaceKnowledge::DeletedAt))
        .col(timestamp_with_time_zone(SpaceKnowledge::CreatedAt))
        .col(timestamp_with_time_zone(SpaceKnowledge::UpdatedAt))
        .index(
            Index::create()
                .name("space_knowledge_space_number")
                .unique()
                .col(SpaceKnowledge::SpaceId)
                .col(SpaceKnowledge::Number),
        )
        .index(
            Index::create()
                .name("space_knowledge_space_name_key")
                .unique()
                .col(SpaceKnowledge::SpaceId)
                .col(SpaceKnowledge::NameKey),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpaceKnowledge::Table, SpaceKnowledge::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .to_owned()
}
