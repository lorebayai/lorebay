use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    big_integer_null, boolean, text, text_null, timestamp_with_time_zone,
    timestamp_with_time_zone_null, uuid, uuid_null,
};

use super::composite_fk;
use super::identifiers::{
    Export, ExportContents as C, ExportRevocationPosition as P, Space, SpaceTenant,
};
use crate::domain::database_now;

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(exports()).await?;
        manager.create_table(contents()).await?;
        manager.create_table(position()).await?;
        for index in indexes() {
            manager.create_index(index).await?;
        }
        let db = manager.get_connection();
        let now = database_now(db).await?.fixed_offset();
        db.execute(
            Query::insert()
                .into_table(P::Table)
                .columns([P::Id, P::CreatedAt, P::UpdatedAt])
                .values_panic([true.into(), now.into(), now.into()]),
        )
        .await?;
        Ok(())
    }
}

fn exports() -> TableCreateStatement {
    Table::create()
        .table(Export::Table)
        .col(uuid(Export::Id).primary_key())
        .col(uuid(Export::TenantId))
        .col(uuid_null(Export::SpaceId))
        .col(boolean(Export::SpaceDeleted).default(false))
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
        .col(timestamp_with_time_zone_null(Export::RevokedAt))
        .col(uuid_null(Export::RevokedByTombstoneId))
        .col(timestamp_with_time_zone_null(Export::CaughtUpAt))
        .col(timestamp_with_time_zone(Export::RevocationSince))
        .col(timestamp_with_time_zone(Export::RecordErasureSince))
        .check((
            Alias::new("export_revoked_check"),
            paired(Export::RevokedAt, Export::RevokedByTombstoneId),
        ))
        .check((
            Alias::new("export_space_deleted_space_id_check"),
            Expr::col(Export::SpaceDeleted)
                .eq(false)
                .or(Expr::col(Export::SpaceId).is_null()),
        ))
        .index(
            Index::create()
                .name("export_tenant_id_id_key")
                .col(Export::TenantId)
                .col(Export::Id)
                .unique(),
        )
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
        .to_owned()
}

fn contents() -> TableCreateStatement {
    Table::create()
        .table(C::Table)
        .col(uuid(C::TenantId))
        .col(uuid(C::ExportId))
        .col(text(C::ScopeKind))
        .col(uuid(C::ScopeId))
        .col(uuid_null(C::IncludedTombstoneId))
        .primary_key(
            Index::create()
                .name("export_contents_pkey")
                .col(C::TenantId)
                .col(C::ExportId)
                .col(C::ScopeKind)
                .col(C::ScopeId),
        )
        .check((
            Alias::new("export_contents_scope_kind_check"),
            Expr::col(C::ScopeKind).is_in(["space", "record", "file", "version"]),
        ))
        .foreign_key(&mut composite_fk(
            "export_contents_tenant_id_export_id_fkey",
            C::Table,
            (C::TenantId, C::ExportId),
            Export::Table,
            (Export::TenantId, Export::Id),
        ))
        .to_owned()
}

fn position() -> TableCreateStatement {
    Table::create()
        .table(P::Table)
        .col(ColumnDef::new(P::Id).boolean().not_null())
        .primary_key(
            Index::create()
                .name("export_revocation_position_pkey")
                .col(P::Id),
        )
        .col(timestamp_with_time_zone_null(P::TombstoneCreatedAt))
        .col(uuid_null(P::TombstoneId))
        .col(timestamp_with_time_zone(P::CreatedAt))
        .col(timestamp_with_time_zone(P::UpdatedAt))
        .check((
            Alias::new("export_revocation_position_id_check"),
            Expr::col(P::Id).eq(true),
        ))
        .check((
            Alias::new("export_revocation_position_tombstone_check"),
            paired(P::TombstoneCreatedAt, P::TombstoneId),
        ))
        .to_owned()
}

fn paired(first: impl IntoColumnRef, second: impl IntoColumnRef) -> Expr {
    let first = Expr::col(first);
    let second = Expr::col(second);
    first
        .clone()
        .is_null()
        .and(second.clone().is_null())
        .or(first.is_not_null().and(second.is_not_null()))
}

fn indexes() -> [IndexCreateStatement; 6] {
    [
        super::index(
            "export_tenant_id_started_by_started_at_idx",
            Export::Table,
            [Export::TenantId, Export::StartedBy, Export::StartedAt],
        ),
        Index::create()
            .name("export_uncaught_ready_idx")
            .table(Export::Table)
            .col(Export::ReadyAt)
            .col(Export::Id)
            .and_where(
                Expr::col(Export::ReadyAt)
                    .is_not_null()
                    .or(Expr::col(Export::RunningScope).is_null())
                    .and(Expr::col(Export::CaughtUpAt).is_null())
                    .and(Expr::col(Export::RevokedAt).is_null()),
            )
            .to_owned(),
        super::index(
            "export_space_id_id_idx",
            Export::Table,
            [Export::SpaceId, Export::Id],
        ),
        super::index(
            "export_retain_until_idx",
            Export::Table,
            [Export::RetainUntil],
        ),
        super::index(
            "export_contents_tenant_id_scope_kind_scope_id_export_id_idx",
            C::Table,
            [C::TenantId, C::ScopeKind, C::ScopeId, C::ExportId],
        ),
        super::index("export_contents_export_id_idx", C::Table, [C::ExportId]),
    ]
}
