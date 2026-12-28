use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{
    json_binary_null, text, text_null, timestamp_with_time_zone, uuid, uuid_null,
};

use super::identifiers::{SpacePersonRequest as Request, SpaceTenant as Tenant};
use super::{composite_fk, index};

#[derive(DeriveMigrationName)]
pub(crate) struct Migration;

#[async_trait::async_trait]
impl MigrationTrait for Migration {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager.create_table(org_join()).await?;
        manager
            .create_index(index(
                "agent_org_join_request_id_idx",
                AgentOrgJoin::Table,
                [AgentOrgJoin::RequestId],
            ))
            .await
    }
}

#[derive(Clone, Copy, DeriveIden)]
enum AgentOrgJoin {
    AgentId,
    CreatedAt,
    Id,
    ReasonCode,
    ReasonValues,
    RequestId,
    State,
    Table,
    TenantId,
    UpdatedAt,
}

fn org_join() -> TableCreateStatement {
    Table::create()
        .table(AgentOrgJoin::Table)
        .col(uuid(AgentOrgJoin::Id).primary_key())
        .col(uuid(AgentOrgJoin::TenantId))
        .col(uuid(AgentOrgJoin::AgentId))
        .col(text(AgentOrgJoin::State))
        .check((
            "agent_org_join_state_check",
            Expr::col(AgentOrgJoin::State).is_in(["pending", "admitted", "declined"]),
        ))
        .col(uuid_null(AgentOrgJoin::RequestId))
        .col(text_null(AgentOrgJoin::ReasonCode))
        .col(json_binary_null(AgentOrgJoin::ReasonValues))
        .col(timestamp_with_time_zone(AgentOrgJoin::CreatedAt))
        .col(timestamp_with_time_zone(AgentOrgJoin::UpdatedAt))
        .index(
            Index::create()
                .unique()
                .name("agent_org_join_tenant_id_agent_id_key")
                .col(AgentOrgJoin::TenantId)
                .col(AgentOrgJoin::AgentId),
        )
        .foreign_key(
            ForeignKey::create()
                .name("agent_org_join_tenant_id_fkey")
                .from(AgentOrgJoin::Table, AgentOrgJoin::TenantId)
                .to(Tenant::Table, Tenant::Id),
        )
        .foreign_key(&mut composite_fk(
            "agent_org_join_tenant_id_request_id_fkey",
            AgentOrgJoin::Table,
            (AgentOrgJoin::TenantId, AgentOrgJoin::RequestId),
            Request::Table,
            (Request::TenantId, Request::Id),
        ))
        .to_owned()
}
