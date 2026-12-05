use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{big_integer, text, timestamp_with_time_zone, uuid};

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
        Ok(())
    }
}

fn space() -> TableCreateStatement {
    Table::create()
        .table(Space::Table)
        .col(uuid(Space::Id).primary_key())
        .col(big_integer(Space::Number))
        .col(uuid(Space::TenantId))
        .col(text(Space::Name))
        .col(text(Space::Summary))
        .col(big_integer(Space::NextTaskNumber).default(1))
        .col(big_integer(Space::NextKnowledgeNumber).default(1))
        .col(big_integer(Space::NextAgentFileNumber).default(1))
        .col(big_integer(Space::NextPersonRequestNumber).default(1))
        .col(timestamp_with_time_zone(Space::CreatedAt))
        .col(timestamp_with_time_zone(Space::UpdatedAt))
        .index(
            Index::create()
                .name("space_tenant_number")
                .unique()
                .col(Space::TenantId)
                .col(Space::Number),
        )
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
        .col(big_integer(Member::SpaceNumber))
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
        .index(
            Index::create()
                .name("member_account_space_number")
                .unique()
                .col(Member::AccountId)
                .col(Member::SpaceNumber),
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
