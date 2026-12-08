use std::collections::BTreeMap;

use sea_orm::sea_query::LockType;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountRepository<'_, C> {
    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_namespace(&self, tenant_id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::NamespaceTenantId.eq(tenant_id))
            .one(self.connection)
            .await
    }

    pub async fn namespace_ids(&self, tenant_ids: &[Uuid]) -> Result<BTreeMap<Uuid, Uuid>, DbErr> {
        if tenant_ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        Ok(Entity::find()
            .select_only()
            .column(Column::NamespaceTenantId)
            .column(Column::Id)
            .filter(Column::NamespaceTenantId.is_in(tenant_ids.iter().copied()))
            .into_tuple::<(Uuid, Uuid)>()
            .all(self.connection)
            .await?
            .into_iter()
            .collect())
    }

    pub async fn lock_key_share(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::KeyShare);
        }
        query.one(self.connection).await
    }

    pub async fn lock_for_no_key_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
}
