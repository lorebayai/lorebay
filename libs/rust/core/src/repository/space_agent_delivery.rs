use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect, TryInsertResult,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_agent_delivery::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeliveryKey<'a> {
    pub tenant_id: Uuid,
    pub agent_sign_in_id: Uuid,
    pub agent_id: Uuid,
    pub session_key: &'a str,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceAgentDeliveryRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SpaceAgentDeliveryRepository<'_, C> {
    pub async fn find(&self, key: DeliveryKey<'_>) -> Result<Option<Model>, DbErr> {
        self.scoped_query(key).one(self.connection).await
    }

    pub async fn lock_by_key(&self, key: DeliveryKey<'_>) -> Result<Option<Model>, DbErr> {
        let mut query = self.scoped_query(key);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::Update);
        }
        query.one(self.connection).await
    }

    pub async fn insert_if_absent(&self, model: ActiveModel) -> Result<bool, DbErr> {
        let result = Entity::insert(model)
            .on_conflict(
                OnConflict::columns([
                    Column::TenantId,
                    Column::AgentSignInId,
                    Column::AgentId,
                    Column::SessionKey,
                ])
                .do_nothing()
                .to_owned(),
            )
            .try_insert()
            .exec(self.connection)
            .await?;
        Ok(matches!(result, TryInsertResult::Inserted(_)))
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn delete_tenant(&self, tenant_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    fn scoped_query(&self, key: DeliveryKey<'_>) -> sea_orm::Select<Entity> {
        Entity::find()
            .filter(Column::TenantId.eq(key.tenant_id))
            .filter(Column::AgentSignInId.eq(key.agent_sign_in_id))
            .filter(Column::AgentId.eq(key.agent_id))
            .filter(Column::SessionKey.eq(key.session_key))
    }
}

pub(crate) fn pair_columns(model: &Model) -> (Uuid, Uuid) {
    (model.space_id, model.agent_admission)
}

pub(crate) fn delivery_active_update(
    existing: Model,
    (space_id, agent_admission): (Uuid, Uuid),
    now: DateTimeWithTimeZone,
) -> ActiveModel {
    use sea_orm::{IntoActiveModel, Set};
    let mut active = existing.into_active_model();
    active.space_id = Set(space_id);
    active.agent_admission = Set(agent_admission);
    active.updated_at = Set(now);
    active
}
