use chrono::{DateTime, FixedOffset};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::session::SESSION_ID_BATCH_SIZE;
use super::{delete_matching_ids, expired_owner_page};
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
        let mut filter = Condition::all()
            .add(Column::AccountId.eq(account_id))
            .add(Column::Status.eq(status))
            .add(Column::FreshChallenge.is_null());
        if let Some(through) = through {
            filter = filter.add(Column::CreatedAt.lte(through));
        }
        self.delete_in_id_order(filter).await.map(|_| ())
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
            .add(Column::Id.is_in(ids.iter().copied()))
            .add(owner)
            .add(Column::ExpiresAt.lte(stored_time(now)?));
        self.delete_in_id_order(filter).await
    }

    pub async fn delete_in_tenant(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
    ) -> Result<(), DbErr> {
        let mut filter = Condition::all().add(Column::TenantId.eq(tenant_id));
        if let Some(account_id) = account_id {
            filter = filter.add(Column::AccountId.eq(account_id));
        }
        self.delete_in_id_order(filter).await.map(|_| ())
    }

    async fn delete_in_id_order(&self, filter: Condition) -> Result<Vec<Uuid>, DbErr> {
        let query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(filter)
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        let ids = query.into_tuple::<Uuid>().all(self.connection).await?;
        let mut deleted = Vec::new();
        for batch in ids.chunks(SESSION_ID_BATCH_SIZE) {
            deleted.extend(
                delete_matching_ids::<Entity>(
                    self.connection,
                    Column::Id,
                    batch,
                    Condition::all(),
                    |row| row.id,
                )
                .await?,
            );
        }
        Ok(deleted)
    }
}
