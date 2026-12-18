use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, boolean, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid,
};
use sea_orm_migration::sea_orm::DbBackend;

use super::identifiers::*;
use super::{composite_fk, length};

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
    let mut table = Table::create()
        .table(SpaceKnowledge::Table)
        .col(uuid(SpaceKnowledge::Id).primary_key())
        .col(uuid(SpaceKnowledge::TenantId))
        .col(uuid(SpaceKnowledge::SpaceId))
        .col(big_integer(SpaceKnowledge::Number))
        .col(text(SpaceKnowledge::Path))
        .col(text_null(SpaceKnowledge::DisplayName))
        .col(path_key)
        .col(big_integer_null(SpaceKnowledge::LatestVersion))
        .col(boolean(SpaceKnowledge::Rule).default(false))
        .col(timestamp_with_time_zone_null(SpaceKnowledge::DeletedAt))
        .col(timestamp_with_time_zone(SpaceKnowledge::CreatedAt))
        .col(timestamp_with_time_zone(SpaceKnowledge::UpdatedAt))
        .index(
            Index::create()
                .name("space_knowledge_tenant_id_id_key")
                .unique()
                .col(SpaceKnowledge::TenantId)
                .col(SpaceKnowledge::Id),
        )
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
        .to_owned();
    knowledge_checks_and_keys(&mut table);
    knowledge_text_checks(&mut table);
    table
}

fn knowledge_checks_and_keys(table: &mut TableCreateStatement) {
    table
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
        .foreign_key(&mut composite_fk(
            "space_knowledge_tenant_id_space_id_fkey",
            SpaceKnowledge::Table,
            (SpaceKnowledge::TenantId, SpaceKnowledge::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ));
}

fn knowledge_text_checks(table: &mut TableCreateStatement) {
    table
        .check((
            "space_knowledge_path_check",
            length(SpaceKnowledge::Path).between(1, 200),
        ))
        .check((
            "space_knowledge_display_name_check",
            Expr::col(SpaceKnowledge::DisplayName)
                .is_null()
                .or(length(SpaceKnowledge::DisplayName).between(1, 200)),
        ));
}
