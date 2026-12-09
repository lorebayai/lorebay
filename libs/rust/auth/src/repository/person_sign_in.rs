use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, LockType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{delete_in_tenant, delete_matching_ids, expired_owner_page, no_refresh_history};
use crate::domain::id::decode_random_id;
use crate::domain::stored::stored_time;
use crate::entity::person_sign_in::{ActiveModel, Column, Entity, Model};
use crate::entity::refresh_token_history;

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

    pub async fn expired_page(
        &self,
        expires_at: i64,
        last_used_before: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        expired_owner_page::<Entity, Uuid>(
            self.connection,
            (Column::Id, Column::TenantId),
            expired_condition(expires_at, last_used_before)?,
            after,
            limit,
        )
        .await
    }

    pub async fn delete_expired_in_tenant(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
        expires_at: i64,
        last_used_before: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        let filter = Condition::all()
            .add(Column::TenantId.eq(tenant_id))
            .add(expired_condition(expires_at, last_used_before)?);
        delete_matching_ids::<Entity>(self.connection, Column::Id, ids, filter, |row| row.id).await
    }

    pub async fn lock_expired_for_no_key_update(
        &self,
        ids: &[Uuid],
        expires_at: i64,
        last_used_before: i64,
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
            .filter(
                Condition::any()
                    .add(Column::ExpiresAt.lte(stored_time(expires_at)?))
                    .add(Column::LastUsedAt.lte(stored_time(last_used_before)?)),
            )
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.into_tuple::<Uuid>().all(self.connection).await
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

fn expired_condition(expires_at: i64, last_used_before: i64) -> Result<Condition, DbErr> {
    Ok(Condition::all()
        .add(
            Condition::any()
                .add(Column::ExpiresAt.lte(stored_time(expires_at)?))
                .add(Column::LastUsedAt.lte(stored_time(last_used_before)?)),
        )
        .add(no_refresh_history(
            refresh_token_history::Column::PersonSignInId,
            Entity,
            Column::Id,
        )))
}
