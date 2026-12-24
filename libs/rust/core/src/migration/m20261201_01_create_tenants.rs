use lorebay_types::INDEXED_LINE_CEILING;
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    boolean, text, text_null, timestamp_with_time_zone, timestamp_with_time_zone_null, uuid,
    uuid_null,
};
use sea_orm_migration::sea_orm::{DbBackend, Statement};
use sea_orm_migration::sea_query::extension::postgres::Extension;

use super::identifiers::*;
use super::{index, length};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        create_pg_trgm(manager).await?;
        manager.create_table(tenant()).await?;
        manager.create_table(tenant_slug()).await?;
        manager
            .create_index(index(
                "space_tenant_slug_tenant_id_idx",
                SpaceTenantSlug::Table,
                [SpaceTenantSlug::TenantId],
            ))
            .await?;
        manager.create_table(person()).await?;
        manager.create_table(agent_activity()).await?;
        manager
            .create_index(
                Index::create()
                    .name("space_person_tenant_username")
                    .table(SpacePerson::Table)
                    .unique()
                    .col(SpacePerson::TenantId)
                    .col(SpacePerson::Username)
                    .and_where(Expr::col(SpacePerson::RemovedAt).is_null())
                    .to_owned(),
            )
            .await?;
        Ok(())
    }
}

fn tenant() -> TableCreateStatement {
    Table::create()
        .table(SpaceTenant::Table)
        .col(uuid(SpaceTenant::Id).primary_key())
        .col(text(SpaceTenant::Name))
        .check((
            "space_tenant_name_check",
            length(SpaceTenant::Name).between(1, INDEXED_LINE_CEILING),
        ))
        .col(text(SpaceTenant::Slug))
        .check((
            "space_tenant_slug_check",
            length(SpaceTenant::Slug).between(1, 63),
        ))
        .col(uuid_null(SpaceTenant::CreatorPersonId))
        .col(timestamp_with_time_zone(SpaceTenant::CreatedAt))
        .col(timestamp_with_time_zone_null(SpaceTenant::DeletedAt))
        .to_owned()
}

fn tenant_slug() -> TableCreateStatement {
    Table::create()
        .table(SpaceTenantSlug::Table)
        .col(text(SpaceTenantSlug::Slug).primary_key())
        .check((
            "space_tenant_slug_slug_check",
            length(SpaceTenantSlug::Slug).between(1, 63),
        ))
        .col(uuid_null(SpaceTenantSlug::TenantId))
        .col(timestamp_with_time_zone_null(SpaceTenantSlug::RetainedAt))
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
        .col(uuid(SpacePerson::Id).primary_key())
        .col(uuid(SpacePerson::TenantId))
        .col(text(SpacePerson::Username))
        .col(text(SpacePerson::Name))
        .col(text(SpacePerson::NameFolded).default(""))
        .col(timestamp_with_time_zone(SpacePerson::CreatedAt))
        .col(timestamp_with_time_zone_null(SpacePerson::RemovedAt))
        .col(boolean(SpacePerson::Left).default(false))
        .col(uuid(SpacePerson::ContextOwner))
        .col(text_null(SpacePerson::TakesOwnerless))
        .check(
            Expr::col(SpacePerson::TakesOwnerless)
                .is_in(["first", "fallback"])
                .or(Expr::col(SpacePerson::TakesOwnerless).is_null()),
        )
        .col(text_null(SpacePerson::SpaceRoleCap))
        .col(text_null(SpacePerson::SpaceRoleCapSetBy))
        .col(boolean(SpacePerson::Reach).default(false))
        .check(Expr::col(SpacePerson::SpaceRoleCap).is_in([
            "owner",
            "admin",
            "contributor",
            "viewer",
        ]))
        .check(length(SpacePerson::SpaceRoleCapSetBy).between(1, INDEXED_LINE_CEILING))
        .check(
            Expr::col(SpacePerson::SpaceRoleCap)
                .is_null()
                .eq(Expr::col(SpacePerson::SpaceRoleCapSetBy).is_null()),
        )
        .index(
            Index::create()
                .name("space_person_tenant_id_id_key")
                .unique()
                .col(SpacePerson::TenantId)
                .col(SpacePerson::Id),
        )
        .foreign_key(
            ForeignKey::create()
                .from(SpacePerson::Table, SpacePerson::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id),
        )
        .to_owned()
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaORM runs no ExtensionCreateStatement"
)]
async fn create_pg_trgm(manager: &SchemaManager<'_>) -> Result<(), DbErr> {
    if manager.get_database_backend() == DbBackend::Postgres {
        let sql = Extension::create()
            .name("pg_trgm")
            .if_not_exists()
            .to_owned()
            .to_string(PostgresQueryBuilder);
        manager
            .get_connection()
            .execute_raw(Statement::from_string(DbBackend::Postgres, sql))
            .await?;
    }
    Ok(())
}

fn agent_activity() -> TableCreateStatement {
    Table::create()
        .table(AgentActivity::Table)
        .col(uuid(AgentActivity::TenantId))
        .col(uuid(AgentActivity::AgentId))
        .col(timestamp_with_time_zone(AgentActivity::LastCalledAt))
        .col(timestamp_with_time_zone(AgentActivity::CreatedAt))
        .col(timestamp_with_time_zone(AgentActivity::UpdatedAt))
        .primary_key(
            Index::create()
                .name("agent_activity_pkey")
                .col(AgentActivity::TenantId)
                .col(AgentActivity::AgentId),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_activity_tenant_id_fkey")
                .from(AgentActivity::Table, AgentActivity::TenantId)
                .to(SpaceTenant::Table, SpaceTenant::Id)
                .on_delete(ForeignKeyAction::NoAction),
        )
        .to_owned()
}
