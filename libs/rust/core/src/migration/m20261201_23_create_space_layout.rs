use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, json_binary, text, text_null, timestamp_with_time_zone, uuid,
};

use super::identifiers::Space;
use super::{composite_fk, index};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(layout()).await?;
        manager
            .create_index(index(
                "space_layout_space_id_idx",
                SpaceLayout::Table,
                [SpaceLayout::SpaceId],
            ))
            .await
    }
}

#[derive(DeriveIden, Clone, Copy)]
enum SpaceLayout {
    CreatedAt,
    Id,
    Page,
    Revision,
    SavedAt,
    SavedBy,
    SpaceId,
    Table,
    Template,
    TenantId,
    UpdatedAt,
    Widgets,
}

fn layout() -> TableCreateStatement {
    Table::create()
        .table(SpaceLayout::Table)
        .col(uuid(SpaceLayout::Id).primary_key())
        .col(uuid(SpaceLayout::TenantId))
        .col(uuid(SpaceLayout::SpaceId))
        .col(text(SpaceLayout::Page))
        .check((
            "space_layout_page_check",
            Expr::col(SpaceLayout::Page).is_in(["overview", "files"]),
        ))
        .col(text_null(SpaceLayout::Template))
        .check((
            "space_layout_template_check",
            Expr::col(SpaceLayout::Template).is_in([
                "balanced",
                "goal_push",
                "operations",
                "knowledge_hub",
                "showcase",
            ]),
        ))
        .col(json_binary(SpaceLayout::Widgets))
        .col(big_integer(SpaceLayout::Revision))
        .check((
            "space_layout_revision_check",
            Expr::col(SpaceLayout::Revision).gte(1),
        ))
        .col(uuid(SpaceLayout::SavedBy))
        .col(timestamp_with_time_zone(SpaceLayout::SavedAt))
        .col(timestamp_with_time_zone(SpaceLayout::CreatedAt))
        .col(timestamp_with_time_zone(SpaceLayout::UpdatedAt))
        .index(
            Index::create()
                .unique()
                .name("space_layout_tenant_id_space_id_page_key")
                .col(SpaceLayout::TenantId)
                .col(SpaceLayout::SpaceId)
                .col(SpaceLayout::Page),
        )
        .foreign_key(&mut composite_fk(
            "space_layout_tenant_id_space_id_fkey",
            SpaceLayout::Table,
            (SpaceLayout::TenantId, SpaceLayout::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}
