use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::domain::id::decode_random_id;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::agent_sign_in::{ActiveModel, Column, Entity, Model};
use crate::entity::oauth_client;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSignInRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentSignInRepository<'_, C> {
    pub async fn list(
        &self,
        account_id: &str,
        after: Option<&str>,
        limit: u64,
    ) -> Result<Vec<(Model, Option<oauth_client::Model>)>, DbErr> {
        let mut query = Entity::find().filter(Column::AccountId.eq(stored_id(account_id)));
        if let Some(name) = after {
            query = query.filter(Column::Name.gt(name));
        }
        query
            .order_by_asc(Column::Name)
            .limit(limit)
            .find_also_related(oauth_client::Entity)
            .all(self.connection)
            .await
    }

    pub async fn delete_by_name(&self, account_id: &str, name: &str) -> Result<u64, DbErr> {
        Ok(Entity::delete_many()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::Name.eq(name))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn read_by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn by_random_id(&self, random_id: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RandomId.eq(decode_random_id(random_id)))
            .one(self.connection)
            .await
    }

    pub async fn by_account_and_name(
        &self,
        account_id: &str,
        name: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::Name.eq(name))
            .one(self.connection)
            .await
    }

    pub async fn delete_by_id(&self, id: Uuid) -> Result<(), DbErr> {
        Entity::delete_by_id(id).exec(self.connection).await?;
        Ok(())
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

    pub async fn delete(&self, id: Uuid, account_id: Uuid) -> Result<u64, DbErr> {
        Ok(Entity::delete_by_id(id)
            .filter(Column::AccountId.eq(account_id))
            .exec(self.connection)
            .await?
            .rows_affected)
    }

    pub async fn delete_expired(&self, now: i64) -> Result<u64, DbErr> {
        Ok(Entity::delete_many()
            .filter(Column::RefreshExpiresAt.lte(stored_time(now)?))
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
