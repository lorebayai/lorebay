use std::collections::HashSet;

use sea_orm::sea_query::{LockType, OnConflict};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;

use crate::entity::space_person::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PersonRepository<'_, C> {
    pub async fn all(&self, tenant: &str) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .order_by_asc(Column::Username)
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant))
            .one(self.connection)
            .await
    }

    pub async fn by_username(&self, tenant: &str, username: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Username.eq(username))
            .one(self.connection)
            .await
    }

    pub async fn by_ids(&self, tenant: &str, ids: &[String]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::Id.is_in(ids.iter().cloned().collect::<HashSet<_>>()))
            .all(self.connection)
            .await
    }

    pub async fn list_active(
        &self,
        tenant: &str,
        after: Option<&str>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::RemovedAt.is_null());
        if let Some(after) = after {
            query = query.filter(Column::Username.gt(after));
        }
        query
            .order_by_asc(Column::Username)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn lock_by_id(&self, tenant: &str, id: &str) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<u64, DbErr> {
        Entity::insert(model)
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .exec_without_returning(self.connection)
            .await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }
}
