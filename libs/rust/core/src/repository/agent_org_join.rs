use sea_orm::sea_query::Query;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::agent_org_join::{ActiveModel, Column, Entity, Model};
use crate::entity::space_person_request;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentOrgJoinRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentOrgJoinRepository<'_, C> {
    pub async fn for_agents(&self, tenant: Uuid, agents: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentId.is_in(agents.iter().copied()))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn pending_for_requests(&self, requests: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.is_in(requests.iter().copied()))
            .filter(Column::State.eq("pending"))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn pending_waiting_on(
        &self,
        tenant: Uuid,
        person: Uuid,
    ) -> Result<Vec<Model>, DbErr> {
        let requests = Query::select()
            .column(space_person_request::Column::Id)
            .from(space_person_request::Entity)
            .and_where(space_person_request::Column::TenantId.eq(tenant))
            .and_where(space_person_request::Column::WaitsOn.eq(person))
            .and_where(space_person_request::Column::Status.eq("pending"))
            .and_where(space_person_request::Column::SpaceId.is_null())
            .to_owned();
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::State.eq("pending"))
            .filter(Column::RequestId.in_subquery(requests))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
    }

    pub async fn update_pending(
        &self,
        requests: &[Uuid],
        changes: ActiveModel,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .set(changes)
            .filter(Column::RequestId.is_in(requests.iter().copied()))
            .filter(Column::State.eq("pending"))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_pending(
        &self,
        requests: &[Uuid],
        agents: Option<&[Uuid]>,
    ) -> Result<(), DbErr> {
        let mut query = Entity::delete_many()
            .filter(Column::RequestId.is_in(requests.iter().copied()))
            .filter(Column::State.eq("pending"));
        if let Some(agents) = agents {
            query = query.filter(Column::AgentId.is_in(agents.iter().copied()));
        }
        query.exec(self.connection).await?;
        Ok(())
    }
}
