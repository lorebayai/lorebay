use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_in_tenant, delete_matching_ids, expired_owner_page};
use crate::domain::stored::stored_time;
use crate::entity::device_sign_in_request::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeviceSignInRequestRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> DeviceSignInRequestRepository<'_, C> {
    pub async fn lock_by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find_by_id(id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn by_device_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::DeviceCodeHash.eq(hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn by_user_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::UserCodeHash.eq(hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn read_by_device_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::DeviceCodeHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn read_by_user_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::UserCodeHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn delete_sign_in_requests_by_account(
        &self,
        account_id: Uuid,
        status: &str,
        through: Option<DateTime<FixedOffset>>,
    ) -> Result<(), DbErr> {
        let mut query = Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::Status.eq(status))
            .filter(Column::FreshChallenge.is_null());
        if let Some(through) = through {
            query = query.filter(Column::CreatedAt.lte(through));
        }
        query.exec(self.connection).await?;
        Ok(())
    }

    pub async fn expired_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Option<Uuid>)>, DbErr> {
        expired_owner_page::<Entity, Option<Uuid>>(
            self.connection,
            (Column::Id, Column::AccountId),
            Column::ExpiresAt.lte(stored_time(now)?),
            after,
            limit,
        )
        .await
    }

    pub async fn delete_expired_scoped(
        &self,
        account_id: Option<Uuid>,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        let owner = match account_id {
            Some(account_id) => Column::AccountId.eq(account_id),
            None => Column::AccountId.is_null(),
        };
        let filter = Condition::all()
            .add(owner)
            .add(Column::ExpiresAt.lte(stored_time(now)?));
        delete_matching_ids::<Entity>(self.connection, Column::Id, ids, filter, |row| row.id).await
    }

    pub async fn delete_in_tenant(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
    ) -> Result<(), DbErr> {
        delete_in_tenant::<Entity>(
            self.connection,
            Column::TenantId,
            Column::AccountId,
            tenant_id,
            account_id,
        )
        .await
    }
}
