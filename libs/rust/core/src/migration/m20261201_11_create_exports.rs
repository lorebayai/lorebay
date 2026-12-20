use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer_null, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
    uuid_null,
};

use super::composite_fk;
use super::identifiers::{Export, Space, SpaceTenant};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(Export::Table)
                    .col(uuid(Export::Id).primary_key())
                    .col(uuid(Export::TenantId))
                    .col(uuid_null(Export::SpaceId))
                    .col(text_null(Export::RunningScope))
                    .col(uuid(Export::StartedBy))
                    .col(timestamp_with_time_zone(Export::StartedAt))
                    .col(big_integer_null(Export::ProgressDone))
                    .col(big_integer_null(Export::ProgressTotal))
                    .col(timestamp_with_time_zone_null(Export::ReadyAt))
                    .col(timestamp_with_time_zone_null(Export::ExpiresAt))
                    .col(big_integer_null(Export::Size))
                    .col(text_null(Export::StorageKey))
                    .col(timestamp_with_time_zone(Export::RetainUntil))
                    .index(
                        Index::create()
                            .name("export_tenant_id_running_scope_key")
                            .col(Export::TenantId)
                            .col(Export::RunningScope)
                            .unique(),
                    )
                    .foreign_key(
                        ForeignKey::create()
                            .name("export_tenant_id_fkey")
                            .from(Export::Table, Export::TenantId)
                            .to(SpaceTenant::Table, SpaceTenant::Id)
                            .on_delete(ForeignKeyAction::NoAction),
                    )
                    .foreign_key(&mut composite_fk(
                        "export_tenant_id_space_id_fkey",
                        Export::Table,
                        (Export::TenantId, Export::SpaceId),
                        Space::Table,
                        (Space::TenantId, Space::Id),
                    ))
                    .to_owned(),
            )
            .await?;
        manager
            .create_index(super::index(
                "export_tenant_id_started_by_started_at_idx",
                Export::Table,
                [Export::TenantId, Export::StartedBy, Export::StartedAt],
            ))
            .await
    }
}
