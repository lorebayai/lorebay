use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, big_integer_null, text, timestamp_with_time_zone, uuid,
};
use sea_orm_migration::sea_orm::DbBackend;

use super::identifiers::{
    Space, SpaceAgentFileVersion as Version, SpaceFileText as Text, SpaceSearchName as Name,
};
use super::{composite_fk, index, length};

// Folding can expand the one-megabyte search prefix before it is stored.
const FOLDED_TEXT_CEILING: i64 = 64 * 1024 * 1024;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(search_name()).await?;
        manager.create_table(file_text()).await?;
        manager
            .create_index(index(
                "space_file_text_tenant_id_space_id_file_id_idx",
                Text::Table,
                [Text::TenantId, Text::SpaceId, Text::FileId],
            ))
            .await?;
        for entry in [
            index(
                "space_file_text_limit_bytes_idx",
                Text::Table,
                [Text::LimitBytes, Text::VersionId],
            ),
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
            create_trigram_index(
                manager,
                "space_search_name_name_idx",
                Name::Table,
                Name::Name,
            )
            .await?;
            create_trigram_index(
                manager,
                "space_file_text_text_folded_idx",
                Text::Table,
                Text::TextFolded,
            )
            .await?;
        }
        Ok(())
    }
}

async fn create_trigram_index<T, C>(
    manager: &SchemaManager<'_>,
    name: &str,
    table: T,
    column: C,
) -> Result<(), DbErr>
where
    T: IntoTableRef,
    C: IntoIden,
{
    manager
        .create_index(
            Index::create()
                .name(name)
                .table(table)
                .col(IndexColumn::from(column).with_operator_class(Alias::new("gin_trgm_ops")))
                .index_type(IndexType::Custom(Alias::new("gin").into_iden()))
                .to_owned(),
        )
        .await
}

fn file_text() -> TableCreateStatement {
    Table::create()
        .table(Text::Table)
        .col(uuid(Text::VersionId).primary_key())
        .col(uuid(Text::TenantId))
        .col(uuid(Text::SpaceId))
        .col(uuid(Text::FileId))
        .col(text(Text::Text))
        .col(text(Text::TextFolded))
        .col(big_integer(Text::LimitBytes))
        .col(big_integer_null(Text::SearchedBytes))
        .col(timestamp_with_time_zone(Text::CreatedAt))
        .col(timestamp_with_time_zone(Text::UpdatedAt))
        .foreign_key(&mut composite_fk(
            "space_file_text_tenant_id_version_id_fkey",
            Text::Table,
            (Text::TenantId, Text::VersionId),
            Version::Table,
            (Version::TenantId, Version::Id),
        ))
        .check((
            "space_file_text_text_check",
            length(Text::Text).lte(FOLDED_TEXT_CEILING),
        ))
        .check((
            "space_file_text_text_folded_check",
            length(Text::TextFolded).lte(FOLDED_TEXT_CEILING),
        ))
        .to_owned()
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
