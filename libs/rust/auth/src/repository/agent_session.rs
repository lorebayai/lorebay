use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::agent_session::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSessionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentSessionRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn binding(
        &self,
        tenant: Uuid,
        connection: Uuid,
        session: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentSignInId.eq(connection))
            .filter(Column::SessionKey.eq(session))
            .one(self.connection)
            .await
    }
    /// Deletes the oldest bindings, leaving room for one more among `kept`.
    pub async fn prune_for_new_binding(
        &self,
        tenant: Uuid,
        connection: Uuid,
        kept: u64,
    ) -> Result<(), DbErr> {
        let excess = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentSignInId.eq(connection))
            .order_by_desc(Column::UpdatedAt)
            .order_by_desc(Column::Id)
            .offset(kept.saturating_sub(1))
            .limit(u64::from(u32::MAX))
            .all(self.connection)
            .await?;
        if !excess.is_empty() {
            Entity::delete_many()
                .filter(Column::Id.is_in(excess.into_iter().map(|row| row.id)))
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
