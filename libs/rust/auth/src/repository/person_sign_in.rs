use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, LockType};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr, EntityTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{expired_owner_page, no_refresh_history};
use crate::domain::stored::stored_time;
use crate::entity::person_sign_in::{ActiveModel, Column, Entity, Model};
use crate::entity::refresh_token_history;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonSignInRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> PersonSignInRepository<'_, C> {
    pub async fn lock_by_account_for_update(&self, account_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        let query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .into_tuple::<Uuid>()
        .all(self.connection)
        .await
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
        expires_at: i64,
        last_used_before: i64,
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
            .filter(expired_condition(expires_at, last_used_before)?)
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
