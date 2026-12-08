use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_matching_ids, expired_owner_page};
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::oauth_code::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OauthCodeRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> OauthCodeRepository<'_, C> {
    pub async fn by_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::CodeHash.eq(hash));
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.one(self.connection).await
    }

    pub async fn read_by_hash(&self, hash: &str) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::CodeHash.eq(hash))
            .one(self.connection)
            .await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<(), DbErr> {
        model.update(self.connection).await?;
        Ok(())
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn expired_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        expired_owner_page::<Entity, Uuid>(
            self.connection,
            (Column::Id, Column::TenantId),
            Column::ExpiresAt.lte(stored_time(now)?),
            after,
            limit,
        )
        .await
    }

    pub async fn delete_expired_in_tenant(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        let filter = Condition::all()
            .add(Column::TenantId.eq(tenant_id))
            .add(Column::ExpiresAt.lte(stored_time(now)?));
        delete_matching_ids::<Entity>(self.connection, Column::Id, ids, filter, |row| row.id).await
    }

    pub async fn delete_by_accounts(&self, ids: &[String]) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.is_in(ids.iter().filter_map(|id| stored_id(id))))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}
