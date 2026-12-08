use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer, text, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
};

use super::identifiers::*;
use super::index;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(space()).await?;
        manager.create_table(member()).await?;
        manager
            .create_index(
                index("member_one_owner", Member::Table, [Member::SpaceId])
                    .unique()
                    .and_where(Expr::col(Member::Role).eq("owner"))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(index(
                "member_account_id_created_at_space_id_idx",
                Member::Table,
                [Member::AccountId, Member::CreatedAt, Member::SpaceId],
            ))
            .await?;
        manager.create_table(space_slug()).await?;
        manager
            .create_index(index(
                "space_slug_space_id_idx",
                SpaceSlug::Table,
                [SpaceSlug::SpaceId],
            ))
            .await?;
        Ok(())
    }
}

fn space() -> TableCreateStatement {
    Table::create()
        .table(Space::Table)
        .col(uuid(Space::Id).primary_key())
        .col(uuid(Space::TenantId))
        .col(text(Space::Name))
        .col(text(Space::Summary))
        .col(big_integer(Space::NextTaskNumber).default(1))
        .col(big_integer(Space::NextKnowledgeNumber).default(1))
        .col(big_integer(Space::NextAgentFileNumber).default(1))
        .col(big_integer(Space::NextPersonRequestNumber).default(1))
        .col(timestamp_with_time_zone(Space::CreatedAt))
        .col(timestamp_with_time_zone(Space::UpdatedAt))
        .foreign_key(
            ForeignKey::create()
                .from(Space::Table, Space::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned()
}

fn member() -> TableCreateStatement {
    Table::create()
        .table(Member::Table)
        .col(uuid(Member::Id).primary_key())
        .col(uuid(Member::SpaceId))
        .col(uuid(Member::AccountId))
        .col(text(Member::Role))
        .col(timestamp_with_time_zone(Member::CreatedAt))
        .col(timestamp_with_time_zone(Member::UpdatedAt))
        .index(
            Index::create()
                .name("member_space_account")
                .unique()
                .col(Member::SpaceId)
                .col(Member::AccountId),
        )
        .check(Expr::col(Member::Role).is_in(["owner", "admin", "contributor", "viewer"]))
        .foreign_key(
            ForeignKey::create()
                .from(Member::Table, Member::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(Member::Table, Member::AccountId)
                .to(SpacePerson::Table, SpacePerson::Id),
        )
        .to_owned()
}

fn space_slug() -> TableCreateStatement {
    Table::create()
        .table(SpaceSlug::Table)
        .col(uuid(SpaceSlug::TenantId))
        .col(text(SpaceSlug::Slug))
        .col(uuid(SpaceSlug::SpaceId))
        .col(timestamp_with_time_zone_null(SpaceSlug::RetainedAt))
        .col(timestamp_with_time_zone(SpaceSlug::CreatedAt))
        .col(timestamp_with_time_zone(SpaceSlug::UpdatedAt))
        .primary_key(
            Index::create()
                .name("space_slug_pkey")
                .col(SpaceSlug::TenantId)
                .col(SpaceSlug::Slug),
        )
        .check((
            "space_slug_slug_check",
            length(SpaceSlug::Slug).between(1, 63),
        ))
        .foreign_key(
            ForeignKey::create()
                .name("space_slug_space_id_fkey")
                .from(SpaceSlug::Table, SpaceSlug::SpaceId)
                .to(Space::Table, Space::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_slug_tenant_id_fkey")
                .from(SpaceSlug::Table, SpaceSlug::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned()
}

fn length(column: impl IntoColumnRef) -> Expr {
    Func::cust(Alias::new("length"))
        .arg(Expr::col(column))
        .into()
}
