use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::trim_plan::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TrimPlanRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TrimPlanRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
    }

    pub async fn by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant))
            .one(self.connection)
            .await
    }

    pub async fn lock(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn lock_unstarted(&self, space: Uuid, lead: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::SpaceId.eq(space))
            .filter(Column::LeadPersonId.eq(lead))
            .filter(Column::State.eq("unstarted"));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }
}
