use sea_orm::sea_query::{LockBehavior, LockType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::account_previous_email::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AccountPreviousEmailRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AccountPreviousEmailRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<(), DbErr> {
        model.insert(self.connection).await?;
        Ok(())
    }

    pub async fn all_by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::EventId)
            .all(self.connection)
            .await
    }

    pub async fn by_events(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::EventId.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    pub async fn page(&self, after: Option<Uuid>, limit: u64) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find().order_by_asc(Column::EventId).limit(limit);
        if let Some(after) = after {
            query = query.filter(Column::EventId.gt(after));
        }
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock_with_behavior(LockType::Update, LockBehavior::SkipLocked);
        }
        query.all(self.connection).await
    }

    pub async fn account_page(
        &self,
        account: Uuid,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::AccountId.eq(account))
            .order_by_asc(Column::EventId)
            .limit(limit);
        if let Some(after) = after {
            query = query.filter(Column::EventId.gt(after));
        }
        query.all(self.connection).await
    }

    pub async fn delete_ids(&self, ids: impl IntoIterator<Item = Uuid>) -> Result<u64, DbErr> {
        Ok(Entity::delete_many()
            .filter(Column::EventId.is_in(ids))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn delete_by_account(&self, account: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
