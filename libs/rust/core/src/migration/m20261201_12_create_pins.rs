use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{big_integer, text, timestamp_with_time_zone, uuid, uuid_null};

use super::identifiers::{Space, SpacePin as Pin, SpacePinLock as Lock};
use super::{composite_fk, index};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(pin_lock()).await?;
        manager.create_table(pin()).await?;
        for entry in [
            index(
                "space_pin_lock_tenant_id_space_id_idx",
                Lock::Table,
                [Lock::TenantId, Lock::SpaceId],
            ),
            index("space_pin_tenant_id_idx", Pin::Table, [Pin::TenantId]),
            index("space_pin_outer_id_idx", Pin::Table, [Pin::OuterId]),
            index("space_pin_version_id_idx", Pin::Table, [Pin::VersionId]),
            index(
                "space_pin_target_kind_target_id_idx",
                Pin::Table,
                [Pin::TargetKind, Pin::TargetId],
            ),
        ] {
            manager.create_index(entry).await?;
        }
        Ok(())
    }
}

fn pin_lock() -> TableCreateStatement {
    Table::create()
        .table(Lock::Table)
        .col(uuid(Lock::SpaceId).primary_key())
        .col(uuid(Lock::TenantId))
        .col(timestamp_with_time_zone(Lock::CreatedAt))
        .foreign_key(&mut composite_fk(
            "space_pin_lock_tenant_id_space_id_fkey",
            Lock::Table,
            (Lock::TenantId, Lock::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .to_owned()
}

fn pin() -> TableCreateStatement {
    Table::create()
        .table(Pin::Table)
        .col(uuid(Pin::Id).primary_key())
        .col(uuid(Pin::TenantId))
        .col(uuid(Pin::SpaceId))
        .col(text(Pin::TargetKind))
        .col(uuid(Pin::TargetId))
        .col(uuid(Pin::OuterId))
        .col(uuid_null(Pin::VersionId))
        .col(big_integer(Pin::Place))
        .col(uuid(Pin::PinnedBy))
        .col(timestamp_with_time_zone(Pin::PinnedAt))
        .col(timestamp_with_time_zone(Pin::CreatedAt))
        .col(timestamp_with_time_zone(Pin::UpdatedAt))
        .foreign_key(&mut composite_fk(
            "space_pin_tenant_id_space_id_fkey",
            Pin::Table,
            (Pin::TenantId, Pin::SpaceId),
            Space::Table,
            (Space::TenantId, Space::Id),
        ))
        .index(
            Index::create()
                .unique()
                .name("space_pin_space_id_target_kind_target_id_key")
                .col(Pin::SpaceId)
                .col(Pin::TargetKind)
                .col(Pin::TargetId),
        )
        .index(
            Index::create()
                .unique()
                .name("space_pin_space_id_place_key")
                .col(Pin::SpaceId)
                .col(Pin::Place),
        )
        .check((
            "space_pin_target_kind_check",
            Expr::col(Pin::TargetKind).is_in(["goal", "entry", "live_view", "file", "link"]),
        ))
        .check(("space_pin_place_check", Expr::col(Pin::Place).gte(1)))
        .check((
            "space_pin_version_id_check",
            Expr::col(Pin::TargetKind)
                .eq("file")
                .eq(Expr::col(Pin::VersionId).is_not_null()),
        ))
        .to_owned()
}
