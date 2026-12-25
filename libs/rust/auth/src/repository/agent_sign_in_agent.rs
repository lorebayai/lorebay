use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::stored::stored_time;
use crate::entity::agent_sign_in_agent::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSignInAgentRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentSignInAgentRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn in_connection(&self, tenant: Uuid, connection: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::EndedAt.is_null())
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentSignInId.eq(connection))
            .order_by_asc(Column::AgentId)
            .all(self.connection)
            .await
    }
    pub async fn history_in_connection(
        &self,
        tenant: Uuid,
        connection: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentSignInId.eq(connection))
            .order_by_asc(Column::AgentId)
            .all(self.connection)
            .await
    }

    pub async fn end_agent(
        &self,
        tenant: Uuid,
        agent: Uuid,
        at: i64,
        by: Option<Uuid>,
    ) -> Result<(), DbErr> {
        self.end_agents(tenant, &[agent], at, by).await
    }

    pub async fn end_agents(
        &self,
        tenant: Uuid,
        agents: &[Uuid],
        at: i64,
        by: Option<Uuid>,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::EndedAt, Expr::value(stored_time(at)?))
            .col_expr(Column::EndedBy, Expr::value(by))
            .col_expr(Column::UpdatedAt, Expr::value(stored_time(at)?))
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentId.is_in(agents.iter().copied()))
            .filter(Column::EndedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn for_agents(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.for_column(tenant, Column::AgentId, ids).await
    }

    pub async fn for_connections(&self, tenant: Uuid, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        self.for_column(tenant, Column::AgentSignInId, ids).await
    }

    async fn for_column(
        &self,
        tenant: Uuid,
        column: Column,
        ids: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(column.is_in(ids.iter().copied()))
            .order_by_asc(Column::AgentSignInId)
            .order_by_asc(Column::AgentId)
            .all(self.connection)
            .await
    }
    pub async fn delete_by_sign_in_ids(&self, tenant: Uuid, ids: &[Uuid]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentSignInId.is_in(ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_tenant(&self, tenant: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
