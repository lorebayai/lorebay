use std::collections::BTreeMap;

use lorebay_core::CliSignInEndReason;
use lorebay_database::one_unless_held;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, LockType};
use sea_orm::{
    ActiveEnum as _, ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbBackend, DbErr,
    DeriveActiveEnum, EntityTrait, EnumIter, PaginatorTrait, QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{expired_owner_page, no_refresh_history};
use crate::domain::stored::stored_time;
use crate::entity::person_sign_in::{ActiveModel, Column, Entity, Model};
use crate::entity::refresh_token_history;

#[derive(Clone, Copy, Debug, DeriveActiveEnum, EnumIter, Eq, PartialEq)]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub(crate) enum StoredCliSignInEndReason {
    #[sea_orm(string_value = "expired")]
    Expired,
    #[sea_orm(string_value = "recovered")]
    Recovered,
    #[sea_orm(string_value = "refresh_reused")]
    RefreshReused,
    #[sea_orm(string_value = "removed")]
    Removed,
    #[sea_orm(string_value = "reset")]
    Reset,
    #[sea_orm(string_value = "restored")]
    Restored,
    #[sea_orm(string_value = "signed_out")]
    SignedOut,
    #[sea_orm(string_value = "signed_out_elsewhere")]
    SignedOutElsewhere,
    #[sea_orm(string_value = "unused")]
    Unused,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonSignInRepository<'a, C> {
    pub connection: &'a C,
}

impl From<CliSignInEndReason> for StoredCliSignInEndReason {
    fn from(reason: CliSignInEndReason) -> Self {
        match reason {
            CliSignInEndReason::Expired => Self::Expired,
            CliSignInEndReason::Recovered => Self::Recovered,
            CliSignInEndReason::RefreshReused => Self::RefreshReused,
            CliSignInEndReason::Removed => Self::Removed,
            CliSignInEndReason::Reset => Self::Reset,
            CliSignInEndReason::Restored => Self::Restored,
            CliSignInEndReason::SignedOut => Self::SignedOut,
            CliSignInEndReason::SignedOutElsewhere => Self::SignedOutElsewhere,
            CliSignInEndReason::Unused => Self::Unused,
        }
    }
}

impl From<StoredCliSignInEndReason> for CliSignInEndReason {
    fn from(reason: StoredCliSignInEndReason) -> Self {
        match reason {
            StoredCliSignInEndReason::Expired => Self::Expired,
            StoredCliSignInEndReason::Recovered => Self::Recovered,
            StoredCliSignInEndReason::RefreshReused => Self::RefreshReused,
            StoredCliSignInEndReason::Removed => Self::Removed,
            StoredCliSignInEndReason::Reset => Self::Reset,
            StoredCliSignInEndReason::Restored => Self::Restored,
            StoredCliSignInEndReason::SignedOut => Self::SignedOut,
            StoredCliSignInEndReason::SignedOutElsewhere => Self::SignedOutElsewhere,
            StoredCliSignInEndReason::Unused => Self::Unused,
        }
    }
}

impl<C: ConnectionTrait> PersonSignInRepository<'_, C> {
    pub async fn count_existing_in(&self, ids: &[Uuid]) -> Result<u64, DbErr> {
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .count(self.connection)
            .await
    }

    pub async fn all_by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn lock_by_account_for_update(&self, account_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        self.lock_by_account(account_id, LockType::Update, None)
            .await
    }

    pub async fn lock_by_account_for_no_key_update(
        &self,
        account_id: Uuid,
        created_before: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Uuid>, DbErr> {
        self.lock_by_account(account_id, LockType::NoKeyUpdate, created_before)
            .await
    }

    async fn lock_by_account(
        &self,
        account_id: Uuid,
        lock: LockType,
        created_before: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Uuid>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::Id);
        if let Some(before) = created_before {
            query = query.filter(Column::CreatedAt.lt(before));
        }
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(lock)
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

    /// Moves a live sign-in's last use forward, unless another transaction holds its row.
    pub async fn touch_last_used(
        &self,
        id: Uuid,
        last_used_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let live = Entity::find_by_id(id).filter(Column::EndedAt.is_null());
        if one_unless_held(self.connection, live).await?.is_some() {
            Entity::update_many()
                .col_expr(Column::LastUsedAt, Expr::value(last_used_at))
                .filter(Column::Id.eq(id))
                .filter(Column::LastUsedAt.lt(last_used_at))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn count_unended_in_tenant(
        &self,
        tenant_id: Uuid,
        account_id: Uuid,
    ) -> Result<u64, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::EndedAt.is_null())
            .count(self.connection)
            .await
    }

    pub async fn count_unended_by_tenant(
        &self,
        account_id: Uuid,
        tenant_ids: &[Uuid],
    ) -> Result<BTreeMap<Uuid, u64>, DbErr> {
        if tenant_ids.is_empty() {
            return Ok(BTreeMap::new());
        }
        let rows: Vec<(Uuid, i64)> = Entity::find()
            .select_only()
            .column(Column::TenantId)
            .column_as(Column::Id.count(), "count")
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::TenantId.is_in(tenant_ids.iter().copied()))
            .filter(Column::EndedAt.is_null())
            .group_by(Column::TenantId)
            .into_tuple()
            .all(self.connection)
            .await?;
        Ok(rows
            .into_iter()
            .map(|(tenant, count)| (tenant, u64::try_from(count).unwrap_or(0)))
            .collect())
    }

    pub async fn end_by_ids(
        &self,
        ids: &[Uuid],
        ended_at: DateTimeWithTimeZone,
        reason: CliSignInEndReason,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let stored_reason = StoredCliSignInEndReason::from(reason).to_value();
        let mut ended = Vec::new();
        for chunk in ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let rows = Entity::update_many()
                .col_expr(Column::EndedAt, Expr::value(ended_at))
                .col_expr(Column::EndReason, Expr::value(stored_reason.clone()))
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .filter(Column::EndedAt.is_null())
                .exec_with_returning(self.connection)
                .await?;
            ended.extend(rows.into_iter().map(|row| row.id));
        }
        Ok(ended)
    }

    pub async fn lock_for_no_key_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let query = Entity::find().filter(Column::Id.eq(id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    pub async fn lock_owned_for_no_key_update(
        &self,
        id: Uuid,
        account_id: Uuid,
        tenant_id: Uuid,
    ) -> Result<Option<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::Id.eq(id))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::TenantId.eq(tenant_id));
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        }
        .one(self.connection)
        .await
    }

    /// Live sign-ins after `after`, newest first.
    pub async fn live_page(
        &self,
        (account_id, tenant_id): (Uuid, Uuid),
        (now, last_used_after): (DateTimeWithTimeZone, DateTimeWithTimeZone),
        after: Option<(DateTimeWithTimeZone, Uuid)>,
        limit: u64,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::EndedAt.is_null())
            .filter(Column::ExpiresAt.gt(now))
            .filter(Column::LastUsedAt.gt(last_used_after));
        if let Some((created_at, id)) = after {
            let columns = Expr::tuple([Expr::col(Column::CreatedAt), Expr::col(Column::Id)]);
            let values = Expr::tuple([Expr::val(created_at), Expr::val(id)]);
            query = query.filter(columns.lt(values));
        }
        query
            .order_by_desc(Column::CreatedAt)
            .order_by_desc(Column::Id)
            .limit(limit)
            .all(self.connection)
            .await
    }

    pub async fn lock_in_tenant_for_update(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_in_tenant(tenant_id, account_id, LockType::Update)
            .await
    }

    pub async fn lock_in_tenant_for_no_key_update(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
    ) -> Result<Vec<Model>, DbErr> {
        self.lock_in_tenant(tenant_id, account_id, LockType::NoKeyUpdate)
            .await
    }

    async fn lock_in_tenant(
        &self,
        tenant_id: Uuid,
        account_id: Option<Uuid>,
        lock: LockType,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant_id))
            .order_by_asc(Column::Id);
        if let Some(account_id) = account_id {
            query = query.filter(Column::AccountId.eq(account_id));
        }
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(lock)
        } else {
            query
        }
        .all(self.connection)
        .await
    }

    pub async fn lock_expired_in_tenant_for_no_key_update(
        &self,
        tenant_id: Uuid,
        ids: &[Uuid],
        expires_at: i64,
        last_used_before: i64,
    ) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let query = Entity::find()
            .filter(Column::Id.is_in(sorted))
            .filter(Column::TenantId.eq(tenant_id))
            .filter(expired_condition(expires_at, last_used_before)?)
            .order_by_asc(Column::Id);
        let query = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock(LockType::NoKeyUpdate)
        } else {
            query
        };
        query.all(self.connection).await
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

    pub async fn device_names_by_ids(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .columns([Column::Id, Column::DeviceName])
            .filter(Column::Id.is_in(ids.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await
    }
}

pub(crate) fn decode_end_reason(value: &str) -> Option<CliSignInEndReason> {
    StoredCliSignInEndReason::try_from_value(&value.to_owned())
        .ok()
        .map(Into::into)
}

fn expired_condition(expires_at: i64, last_used_before: i64) -> Result<Condition, DbErr> {
    Ok(Condition::all()
        .add(Column::EndedAt.is_null())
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
