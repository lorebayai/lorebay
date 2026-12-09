use sea_orm::sea_query::LockType;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_in_tenant, delete_matching_ids, expired_owner_page, no_refresh_history};
use crate::domain::id::decode_random_id;
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::agent_sign_in::{ActiveModel, Column, Entity, Model};
use crate::entity::{oauth_client, refresh_token_history};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentSignInRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> AgentSignInRepository<'_, C> {
    pub async fn list(
        &self,
        account_id: &str,
        tenant_id: &str,
        after: Option<&str>,
        limit: u64,
    ) -> Result<Vec<(Model, Option<oauth_client::Model>)>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::TenantId.eq(stored_id(tenant_id)));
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

    pub async fn delete_by_name(
        &self,
        account_id: &str,
        tenant_id: &str,
        name: &str,
    ) -> Result<u64, DbErr> {
        Ok(Entity::delete_many()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::TenantId.eq(stored_id(tenant_id)))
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

    pub async fn expired_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        expired_owner_page::<Entity, Uuid>(
            self.connection,
            (Column::Id, Column::TenantId),
            expired_condition(now)?,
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
            .add(expired_condition(now)?);
        delete_matching_ids::<Entity>(self.connection, Column::Id, ids, filter, |row| row.id).await
    }

    pub async fn lock_expired_for_no_key_update(
        &self,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        let query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::Id.is_in(ids))
            .filter(Column::RefreshExpiresAt.lte(stored_time(now)?))
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.into_tuple::<Uuid>().all(self.connection).await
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

fn expired_condition(now: i64) -> Result<Condition, DbErr> {
    Ok(Condition::all()
        .add(Column::RefreshExpiresAt.lte(stored_time(now)?))
        .add(no_refresh_history(
            refresh_token_history::Column::AgentSignInId,
            Entity,
            Column::Id,
        )))
}
