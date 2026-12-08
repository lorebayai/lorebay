use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_person::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPersonRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountPersonRepository<'_, C> {
    pub async fn in_tenant(&self, tenant_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .all(self.connection)
            .await
    }

    pub async fn by_account_and_tenant(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((account_id, tenant_id))
            .one(self.connection)
            .await
    }

    pub async fn by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .all(self.connection)
            .await
    }

    pub async fn lock_share(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id((account_id, tenant_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_shared();
        }
        query.one(self.connection).await
    }

    pub async fn lock_for_removal(
        &self,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id((account_id, tenant_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_exclusive();
        }
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }
}
