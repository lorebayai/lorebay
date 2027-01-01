use std::collections::{HashMap, HashSet};

use lorebay_database::one_unless_held;
use lorebay_types::sha256_hex;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Expr, ExprTrait, LockType, SimpleExpr};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbBackend, DbErr, EntityTrait, PaginatorTrait,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::session::{ActiveModel, Column, Entity, Model};

pub(crate) const SESSION_ID_BATCH_SIZE: usize = 500;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct EndOthers<'a> {
    pub account: Uuid,
    pub except: Option<Uuid>,
    pub method: Option<&'a str>,
    /// Leaves out sessions an outside issuer started.
    pub lorebay_issued: bool,
    pub signed_in_before: Option<DateTimeWithTimeZone>,
    pub ended_at: DateTimeWithTimeZone,
    pub reason: &'a str,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> SessionRepository<'_, C> {
    pub async fn insert(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.insert(self.connection).await
    }

    pub async fn update(&self, model: ActiveModel) -> Result<Model, DbErr> {
        model.update(self.connection).await
    }

    pub async fn ids_by_account(&self, account_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::AccountId.eq(account_id))
            .into_tuple::<Uuid>()
            .all(self.connection)
            .await
    }

    pub async fn all_by_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn holds_fresh_challenge(&self, text: &str) -> Result<bool, DbErr> {
        let matches = Entity::find()
            .filter(Column::FreshChallengeHash.eq(sha256_hex(text)))
            .filter(Column::FreshChallenge.eq(text))
            .count(self.connection)
            .await?;
        Ok(matches != 0)
    }

    pub async fn lock_for_no_key_update(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        let mut query = Entity::find_by_id(id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query = query.lock(LockType::NoKeyUpdate);
        }
        query.one(self.connection).await
    }

    /// Every session of the account not yet ended, locked `FOR UPDATE` in ID order on Postgres.
    pub async fn lock_open_for_account(&self, account_id: Uuid) -> Result<Vec<Model>, DbErr> {
        let query = Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::EndedAt.is_null())
            .order_by_asc(Column::Id);
        if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .all(self.connection)
        .await
    }

    pub async fn mark_second_step(
        &self,
        id: Uuid,
        passed_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::SecondStepPassedAt, Expr::value(passed_at))
            .filter(Column::Id.eq(id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn record_password_proof(
        &self,
        id: Uuid,
        proved_at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(Column::ProvedAt, Expr::value(proved_at))
            .col_expr(Column::ProvedMethod, Expr::value("password"))
            .filter(Column::Id.eq(id))
            .filter(Column::EndedAt.is_null())
            .filter(
                Column::ProvedAt
                    .is_null()
                    .or(Column::ProvedAt.lt(proved_at)),
            )
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn clear_proof(&self, account_id: Uuid, id: Uuid) -> Result<(), DbErr> {
        Entity::update_many()
            .col_expr(
                Column::ProvedAt,
                Expr::value(Option::<DateTimeWithTimeZone>::None),
            )
            .col_expr(Column::ProvedMethod, Expr::value(Option::<String>::None))
            .filter(Column::Id.eq(id))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::EndedAt.is_null())
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn clear_request_link(
        &self,
        id: Uuid,
        token: &str,
        signed_in_after: DateTimeWithTimeZone,
    ) -> Result<bool, DbErr> {
        let result = Entity::update_many()
            .col_expr(Column::RequestLink, Expr::value(Option::<String>::None))
            .filter(Column::Id.eq(id))
            .filter(Column::RequestLink.eq(token))
            .filter(Column::SignedInAt.gt(signed_in_after))
            .exec(self.connection)
            .await?;
        Ok(result.rows_affected > 0)
    }

    /// Ends the listed sessions that are still open.
    pub async fn end_listed(
        &self,
        ids: &[Uuid],
        ended_at: DateTimeWithTimeZone,
        reason: &str,
    ) -> Result<(), DbErr> {
        for batch in ids.chunks(SESSION_ID_BATCH_SIZE) {
            self.end_matching(Column::Id.is_in(batch.iter().copied()), ended_at, reason)
                .await?;
        }
        Ok(())
    }

    /// Includes ended sessions so the caller can distinguish them from missing sessions.
    pub async fn by_outside_session(
        &self,
        account_id: Uuid,
        outside_session: &str,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::OutsideSession.eq(outside_session))
            .one(self.connection)
            .await
    }

    pub async fn live_session(
        &self,
        id: Uuid,
        cutoff: DateTimeWithTimeZone,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id)
            .filter(Column::EndedAt.is_null())
            .filter(Column::LastUsedAt.gt(cutoff))
            .one(self.connection)
            .await
    }

    pub async fn live_ids_in(
        &self,
        ids: &[Uuid],
        cutoff: DateTimeWithTimeZone,
    ) -> Result<HashSet<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(HashSet::new());
        }
        let mut unique = ids.to_vec();
        unique.sort_unstable();
        unique.dedup();
        let mut live = HashSet::new();
        for chunk in unique.chunks(SESSION_ID_BATCH_SIZE) {
            let found: Vec<Uuid> = Entity::find()
                .select_only()
                .column(Column::Id)
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .filter(Column::EndedAt.is_null())
                .filter(Column::LastUsedAt.gt(cutoff))
                .into_tuple()
                .all(self.connection)
                .await?;
            live.extend(found);
        }
        Ok(live)
    }

    pub async fn signed_in_with_since(
        &self,
        account_id: Uuid,
        method: &str,
        since: DateTimeWithTimeZone,
    ) -> Result<bool, DbErr> {
        let found = Entity::find()
            .select_only()
            .column(Column::Id)
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::Method.eq(method))
            .filter(Column::SignedInAt.gte(since))
            .limit(1)
            .into_tuple::<Uuid>()
            .one(self.connection)
            .await?;
        Ok(found.is_some())
    }

    /// Stores the caller's hour in a live session, unless another transaction holds its row.
    pub async fn touch(&self, id: Uuid, hour: DateTimeWithTimeZone) -> Result<(), DbErr> {
        let live = Entity::find_by_id(id).filter(Column::EndedAt.is_null());
        if one_unless_held(self.connection, live).await?.is_some() {
            Entity::update_many()
                .col_expr(Column::LastUsedAt, Expr::value(hour))
                .filter(Column::Id.eq(id))
                .filter(Column::LastUsedAt.lt(hour))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn end(
        &self,
        id: Uuid,
        ended_at: DateTimeWithTimeZone,
        reason: &str,
    ) -> Result<u64, DbErr> {
        self.end_matching(Column::Id.eq(id), ended_at, reason).await
    }

    pub async fn end_open_for_account(
        &self,
        account_id: Uuid,
        ended_at: DateTimeWithTimeZone,
        reason: &str,
    ) -> Result<(), DbErr> {
        self.end_matching(Column::AccountId.eq(account_id), ended_at, reason)
            .await?;
        Ok(())
    }

    pub async fn end_others(
        &self,
        end: &EndOthers<'_>,
    ) -> Result<Vec<(Uuid, DateTimeWithTimeZone)>, DbErr> {
        let mut query = Entity::find()
            .select_only()
            .column(Column::Id)
            .column(Column::LastUsedAt)
            .filter(Column::AccountId.eq(end.account))
            .filter(Column::EndedAt.is_null())
            .order_by_asc(Column::Id);
        if let Some(except) = end.except {
            query = query.filter(Column::Id.ne(except));
        }
        if let Some(method) = end.method {
            query = query.filter(Column::Method.eq(method));
        }
        if end.lorebay_issued {
            query = query.filter(Column::OutsideSession.is_null());
        }
        if let Some(before) = end.signed_in_before {
            query = query.filter(Column::SignedInAt.lt(before));
        }
        let ids = if self.connection.get_database_backend() == DbBackend::Postgres {
            query.lock_exclusive()
        } else {
            query
        }
        .into_tuple::<(Uuid, DateTimeWithTimeZone)>()
        .all(self.connection)
        .await?;
        for batch in ids.chunks(SESSION_ID_BATCH_SIZE) {
            self.end_matching(
                Column::Id.is_in(batch.iter().map(|(id, _)| *id)),
                end.ended_at,
                end.reason,
            )
            .await?;
        }
        Ok(ids)
    }

    pub async fn end_for_account(
        &self,
        account_id: Uuid,
        id: Uuid,
        ended_at: DateTimeWithTimeZone,
        cutoff: DateTimeWithTimeZone,
    ) -> Result<u64, DbErr> {
        let result = Entity::update_many()
            .col_expr(Column::EndedAt, Expr::value(ended_at))
            .col_expr(Column::EndReason, Expr::value("signed_out"))
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::Id.eq(id))
            .filter(Column::EndedAt.is_null())
            .filter(Column::LastUsedAt.gt(cutoff))
            .exec(self.connection)
            .await?;
        Ok(result.rows_affected)
    }

    pub async fn count_existing_in(&self, ids: &[Uuid]) -> Result<u64, DbErr> {
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .count(self.connection)
            .await
    }

    pub async fn live_by_devices(
        &self,
        account_id: Uuid,
        hashes: &[String],
        cutoff: DateTimeWithTimeZone,
    ) -> Result<HashMap<String, Model>, DbErr> {
        let rows = Entity::find()
            .filter(Column::AccountId.eq(account_id))
            .filter(Column::DeviceHash.is_in(hashes.iter().cloned()))
            .filter(Column::EndedAt.is_null())
            .filter(Column::LastUsedAt.gt(cutoff))
            .order_by_desc(Column::LastUsedAt)
            .order_by_desc(Column::Id)
            .all(self.connection)
            .await?;
        let mut live = HashMap::new();
        for row in rows {
            live.entry(row.device_hash.clone()).or_insert(row);
        }
        Ok(live)
    }

    pub async fn delete_by_account(&self, account_id: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::AccountId.eq(account_id))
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

    pub async fn lock_for_no_key_update_in(&self, ids: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut sorted = ids.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        let mut locked = Vec::new();
        for chunk in sorted.chunks(SESSION_ID_BATCH_SIZE) {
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

    async fn end_matching(
        &self,
        filter: SimpleExpr,
        ended_at: DateTimeWithTimeZone,
        reason: &str,
    ) -> Result<u64, DbErr> {
        let query = Entity::update_many()
            .col_expr(Column::EndedAt, Expr::value(ended_at))
            .col_expr(Column::EndReason, Expr::value(reason))
            .filter(filter)
            .filter(Column::EndedAt.is_null());
        let result = query.exec(self.connection).await?;
        Ok(result.rows_affected)
    }
}
