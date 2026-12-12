use sea_orm::sea_query::LockType;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, DeriveActiveEnum,
    EntityTrait, EnumIter, QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{expired_owner_page, no_refresh_history};
use crate::domain::stored::{stored_id, stored_time};
use crate::entity::agent_sign_in::{ActiveModel, Column, Entity, Model};
use crate::entity::{oauth_client, refresh_token_history};

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(crate) enum PostsSetBy {
    #[sea_orm(string_value = "person")]
    Person,
    #[sea_orm(string_value = "tool")]
    Tool,
}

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

    pub async fn read_by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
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

    pub async fn lock_for_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::Id.eq(id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    pub async fn lock_by_name_for_update(
        &self,
        account_id: &str,
        tenant_id: &str,
        name: &str,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::AccountId.eq(stored_id(account_id)))
            .filter(Column::TenantId.eq(stored_id(tenant_id)))
            .filter(Column::Name.eq(name));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    pub async fn lock_in_tenant_for_update(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .order_by_asc(Column::Id);
        if let Some(account_id) = account_id {
            query = query.filter(Column::AccountId.eq(account_id));
        }
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .all(self.connection)
        .await
    }

    pub async fn lock_expired_for_update(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
        now: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::Id.is_in(sorted))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(expired_condition(now)?)
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        };
        query.into_tuple::<Uuid>().all(self.connection).await
    }

    pub async fn lock_for_no_key_update_in(&self, ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let mut locked = Vec::new();
        for chunk in sorted.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let query = Entity::find()
                .select_only()
                .column(Column::Id)
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .order_by_asc(Column::Id);
            let mut batch = if self.connection.get_database_backend() == DbBackend::Postgres {
                query.lock(LockType::NoKeyUpdate)
            } else {
                query
            }
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await?;
            locked.append(&mut batch);
        }
        Ok(locked)
    }

    pub async fn delete_by_ids(&self, ids: &[Uuid]) -> Result<u64, DbErr> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut deleted = 0_u64;
        for chunk in ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let result = Entity::delete_many()
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
            deleted = deleted.saturating_add(result.rows_affected);
        }
        Ok(deleted)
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
