use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid,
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
    let mut path_key = text_null(SpaceKnowledge::PathKey);
    if backend == DbBackend::Postgres {
        path_key.extra("COLLATE \"C\"");
    }
    Table::create()
        .table(SpaceKnowledge::Table)
        .col(uuid(SpaceKnowledge::Id).primary_key())
        .col(uuid(SpaceKnowledge::SpaceId))
        .col(big_integer(SpaceKnowledge::Number))
        .col(text(SpaceKnowledge::Path))
        .col(text_null(SpaceKnowledge::DisplayName))
        .col(path_key)
        .col(big_integer_null(SpaceKnowledge::LatestVersion))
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
                .name("space_knowledge_space_path_key")
                .unique()
                .col(SpaceKnowledge::SpaceId)
                .col(SpaceKnowledge::PathKey),
        )
        .check(
            Cond::any()
                .add(Expr::col(SpaceKnowledge::LatestVersion).is_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledge::LatestVersion).gte(1))
                        .add(Expr::col(SpaceKnowledge::PathKey).is_not_null()),
                ),
        )
        .check(
            Cond::any()
                .add(Expr::col(SpaceKnowledge::PathKey).is_not_null())
                .add(
                    Cond::all()
                        .add(Expr::col(SpaceKnowledge::LatestVersion).is_null())
                        .add(Expr::col(SpaceKnowledge::DeletedAt).is_not_null()),
                ),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpaceKnowledge::Table, SpaceKnowledge::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .to_owned()
}
