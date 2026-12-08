use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::Expr;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::id::decode_random_id;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::person_sign_in::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonSignInRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PersonSignInRepository<'_, C> {
    pub async fn delete_by_id(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
    }

    pub async fn delete_expired(&self, now: i64) -> Result<u64, DbErr> {
        Ok(Entity::delete_many()
            .filter(Column::ExpiresAt.lte(stored_time(now)?))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn read_by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_random_id(&self, id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RandomId.eq(decode_random_id(id)))
            .one(self.connection)
            .await
    }

    pub async fn by_refresh_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::RefreshTokenHash.eq(hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn read_by_refresh_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RefreshTokenHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn touch_last_used(
        &self,
        id: Uuid,
        last_used_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::LastUsedAt, Expr::value(last_used_at))
            .filter(Column::Id.eq(id))
            .filter(Column::LastUsedAt.lt(last_used_at))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete(&self, id: Uuid, account_id: Uuid) -> Result<u64, DbErr> {
        Ok(Entity::delete_by_id(id)
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn delete_by_accounts(&self, ids: &[String]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.is_in(ids.iter().filter_map(|id| stored_id(id))))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
