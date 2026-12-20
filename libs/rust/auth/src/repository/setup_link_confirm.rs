use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect, Select,
};
use uuid::Uuid;

use crate::entity::setup_link;
use crate::entity::setup_link_confirm::{ActiveModel, Column, Entity, Model};

pub(crate) struct SetupLinkConfirmRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SetupLinkConfirmRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn by_id_with_link(
        &self,
        id: Uuid,
    ) -> Result<Option<(Model, setup_link::Model)>, DbErr> {
        self.with_link(Entity::find_by_id(id)).await
    }

    pub async fn by_code_hash(
        &self,
        account_id: Uuid,
        hash: &str,
    ) -> Result<Option<(Model, setup_link::Model)>, DbErr> {
        self.with_link(
            Entity::find()
                .filter(Column::AccountId.eq(account_id))
                .filter(Column::CodeHash.eq(hash)),
        )
        .await
    }

    async fn with_link(
        &self,
        query: Select<Entity>,
    ) -> Result<Option<(Model, setup_link::Model)>, DbErr> {
        Ok(query
            .find_also_related(setup_link::Entity)
            .one(self.connection)
            .await?
            .and_then(|(confirm, link)| Some((confirm, link?))))
    }

    pub async fn lock_for_acceptance(
        &self,
        tenant_id: Uuid,
        setup_link_id: Uuid,
        account_id: Uuid,
        hash: &str,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::SetupLinkId.eq(setup_link_id))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::CodeHash.eq(hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn delete_in_tenant(&self, tenant_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::TenantId.eq(tenant_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
