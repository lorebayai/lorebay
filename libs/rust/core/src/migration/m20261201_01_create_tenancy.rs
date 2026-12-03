use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{big_integer, big_integer_null, text};

use super::identifiers::*;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(tenant()).await?;
        manager.create_table(tenant_slug()).await?;
        manager.create_table(person()).await?;
        Ok(())
    }
}

fn tenant() -> TableCreateStatement {
    Table::create()
        .table(SpaceTenant::Table)
        .col(text(SpaceTenant::Id).primary_key())
        .col(text(SpaceTenant::Name))
        .col(text(SpaceTenant::Slug))
        .col(text(SpaceTenant::CreatorPersonId))
        .col(big_integer(SpaceTenant::CreatedAt))
        .col(big_integer(SpaceTenant::NextSpaceNumber).default(1))
        .to_owned()
}

fn tenant_slug() -> TableCreateStatement {
    Table::create()
        .table(SpaceTenantSlug::Table)
        .col(text(SpaceTenantSlug::Slug).primary_key())
        .col(text(SpaceTenantSlug::TenantId))
        .col(big_integer_null(SpaceTenantSlug::RetiredAt))
        .foreign_key(
            ForeignKey::create()
                .from(SpaceTenantSlug::Table, SpaceTenantSlug::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned()
}

fn person() -> TableCreateStatement {
    Table::create()
        .table(SpacePerson::Table)
        .col(text(SpacePerson::Id).primary_key())
        .col(text(SpacePerson::TenantId))
        .col(text(SpacePerson::Username))
        .col(text(SpacePerson::Name))
        .col(big_integer(SpacePerson::CreatedAt))
        .col(big_integer_null(SpacePerson::RemovedAt))
        .index(
            Index::create()
                .name("space_person_tenant_username")
                .unique()
                .col(SpacePerson::TenantId)
                .col(SpacePerson::Username),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpacePerson::Table, SpacePerson::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned()
}
