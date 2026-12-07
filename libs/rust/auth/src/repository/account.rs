use std::collections::BTreeSet;

use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect,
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
    pub async fn by_namespace(&self, tenant_id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::NamespaceTenantId.eq(tenant_id))
            .one(self.connection)
            .await
    }

    pub async fn namespace_ids(&self, tenant_ids: &[Uuid]) -> Result<BTreeSet<Uuid>, DbErr> {
        if tenant_ids.is_empty() {
            return Ok(BTreeSet::new());
        }
        Ok(Entity::find()
            .select_only()
            .column(Column::NamespaceTenantId)
            .filter(Column::NamespaceTenantId.is_in(tenant_ids.iter().copied()))
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?
            .into_iter()
            .collect())
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
}
