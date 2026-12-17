use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::agent_session_space::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionSpaceKey<'a> {
    pub tenant_id: Uuid,
    pub agent_sign_in_id: Uuid,
    pub session_key: &'a str,
    pub agent_id: Uuid,
    pub space_id: Uuid,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSessionSpaceRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentSessionSpaceRepository<'_, C> {
    pub async fn find(&self, key: SessionSpaceKey<'_>) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(key.tenant_id))
            .filter(Column::AgentSignInId.eq(key.agent_sign_in_id))
            .filter(Column::SessionKey.eq(key.session_key))
            .filter(Column::AgentId.eq(key.agent_id))
            .filter(Column::SpaceId.eq(key.space_id))
            .one(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn prune_excess_sessions(
        &self,
        tenant: Uuid,
        sign_in: Uuid,
        keep_session_key: &str,
    ) -> Result<(), DbErr> {
        let excess = Entity::find()
            .select_only()
            .column(Column::SessionKey)
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentSignInId.eq(sign_in))
            .filter(Column::SessionKey.ne(keep_session_key))
            .group_by(Column::SessionKey)
            .order_by_desc(Column::UpdatedAt.max())
            .order_by_desc(Column::CreatedAt.max())
            .order_by_desc(Column::SessionKey)
            .offset(MAX_TRACKED_SESSIONS - 1)
            .limit(u64::from(u32::MAX))
            .into_tuple::<String>()
            .all(self.connection)
            .await?;
        if !excess.is_empty() {
            Entity::delete_many()
                .filter(Column::TenantId.eq(tenant))
                .filter(Column::AgentSignInId.eq(sign_in))
                .filter(Column::SessionKey.is_in(excess))
                .exec(self.connection)
                .await?;
        }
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

const MAX_TRACKED_SESSIONS: u64 = 128;
