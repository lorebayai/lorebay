use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{text, uuid};
use sea_orm_migration::sea_orm::DbBackend;

use super::identifiers::{Space, SpaceSearchName as Name};
use super::{composite_fk, index};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(search_name()).await?;
        for entry in [
            index(
                "space_search_name_tenant_id_kind_space_id_idx",
                Name::Table,
                [Name::TenantId, Name::Kind, Name::SpaceId],
            ),
            index(
                "space_search_name_space_id_idx",
                Name::Table,
                [Name::SpaceId],
            ),
        ] {
            manager.create_index(entry).await?;
        }
        // Substring matches need a trigram index, which only Postgres has.
        if manager.get_database_backend() == DbBackend::Postgres {
            manager
                .create_index(
                    Index::create()
                        .name("space_search_name_name_idx")
                        .table(Name::Table)
                        .col(
                            IndexColumn::from(Name::Name)
                                .with_operator_class(Alias::new("gin_trgm_ops")),
                        )
                        .index_type(IndexType::Custom(Alias::new("gin").into_iden()))
                        .to_owned(),
                )
                .await?;
        }
        Ok(())
    }
}

fn search_name() -> TableCreateStatement {
    Table::create()
        .table(Name::Table)
        .col(uuid(Name::TenantId))
        .col(uuid(Name::SpaceId))
        .col(text(Name::Kind))
        .col(uuid(Name::ObjectId))
        .col(text(Name::Name))
        .primary_key(
            Index::create()
                .name("space_search_name_pkey")
                .col(Name::TenantId)
                .col(Name::Kind)
                .col(Name::ObjectId),
        )
        .foreign_key(&mut composite_fk(
            "space_search_name_tenant_id_space_id_fkey",
            Name::Table,
            (Name::TenantId, Name::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .check((
            "space_search_name_kind_check",
            Expr::col(Name::Kind).is_in(["space", "goal", "task", "knowledge", "file"]),
        ))
        .to_owned()
}
