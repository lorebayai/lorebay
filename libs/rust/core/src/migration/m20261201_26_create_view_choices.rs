use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{json_binary, text, timestamp_with_time_zone, uuid};

use super::identifiers::{SpacePerson as Person, SpaceTenant as Tenant};
use super::{composite_fk, index};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(view_choice()).await?;
        manager
            .create_index(index(
                "space_view_choice_account_id_idx",
                SpaceViewChoice::Table,
                [SpaceViewChoice::AccountId],
            ))
            .await
    }
}

#[derive(DeriveIden, Clone, Copy)]
enum SpaceViewChoice {
    AccountId,
    Choice,
    Id,
    PersonId,
    Table,
    TenantId,
    UpdatedAt,
    View,
}

fn view_choice() -> TableCreateStatement {
    Table::create()
        .table(SpaceViewChoice::Table)
        .col(uuid(SpaceViewChoice::Id).primary_key())
        .col(uuid(SpaceViewChoice::TenantId))
        .col(uuid(SpaceViewChoice::PersonId))
        .col(uuid(SpaceViewChoice::AccountId))
        .col(text(SpaceViewChoice::View))
        .check((
            "space_view_choice_view_check",
            Expr::col(SpaceViewChoice::View).is_in(["live_view", "knowledge_view", "library_view"]),
        ))
        .col(json_binary(SpaceViewChoice::Choice))
        .col(timestamp_with_time_zone(SpaceViewChoice::UpdatedAt))
        .index(
            Index::create()
                .unique()
                .name("space_view_choice_tenant_id_person_id_view_key")
                .col(SpaceViewChoice::TenantId)
                .col(SpaceViewChoice::PersonId)
                .col(SpaceViewChoice::View),
        )
        .foreign_key(
            ForeignKey::create()
                .name("space_view_choice_tenant_id_fkey")
                .from(SpaceViewChoice::Table, SpaceViewChoice::TenantId)
                .to(Tenant::Table, Tenant::Id),
        )
        .foreign_key(&mut composite_fk(
            "space_view_choice_tenant_id_person_id_fkey",
            SpaceViewChoice::Table,
            (SpaceViewChoice::TenantId, SpaceViewChoice::PersonId),
            Person::Table,
            (Person::TenantId, Person::Id),
        ))
        .to_owned()
}
