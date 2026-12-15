use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::setup_link::{ActiveModel, Column, Entity, Model};

pub(crate) const CODE_LABEL: &str = "setup-link";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SetupLinkRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SetupLinkRepository<'_, C> {
    pub async fn by_id(&self, tenant: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::TenantId.eq(tenant))
            .one(self.connection)
            .await
    }

    pub async fn by_code_hash(&self, code_hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::CodeHash.eq(code_hash))
            .one(self.connection)
            .await
    }

    pub async fn live_naming(
        &self,
        email_key: &str,
        now: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::EmailKey.eq(email_key))
            .filter(Column::UsedAt.is_null())
            .filter(Column::ExpiresAt.gt(now))
            .order_by_asc(Column::CreatedAt)
            .one(self.connection)
            .await
    }

    pub async fn lock_by_tenant_and_email_key(
        &self,
        tenant_id: Uuid,
        email_key: &str,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::EmailKey.eq(email_key));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn lock_in_tenant(&self, tenant_id: Uuid, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id).filter(Column::TenantId.eq(tenant_id));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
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
}
