use sea_orm::sea_query::{Expr, ExprTrait, Func, Iden, Order, Query, SimpleExpr};
use sea_orm::{ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::delete_matching_ids;
use crate::domain::stored::stored_time;
use crate::entity::refresh_token_history::{ActiveModel, Column, Entity, Model};
use crate::entity::{agent_sign_in, person_sign_in, session};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RefreshTokenHistoryRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> RefreshTokenHistoryRepository<'_, C> {
    pub async fn by_hash(&self, hash: &str, now: i64) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::TokenHash.eq(hash))
            .filter(Column::ExpiresAt.gt(stored_time(now)?))
            .one(self.connection)
            .await
    }

    pub async fn insert(&self, model: ActiveModel) -> Result<(), DbErr> {
        model.insert(self.connection).await?;
        Ok(())
    }

    pub async fn expired_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid)>, DbErr> {
        let mut query = Query::select()
            .column((Entity, Column::Id))
            .expr(Func::coalesce([
                Expr::col((person_sign_in::Entity, person_sign_in::Column::AccountId)),
                Expr::col((agent_sign_in::Entity, agent_sign_in::Column::AccountId)),
                Expr::col((session::Entity, session::Column::AccountId)),
            ]))
            .from(Entity)
            .left_join(
                person_sign_in::Entity,
                Expr::col((Entity, Column::PersonSignInId))
                    .equals((person_sign_in::Entity, person_sign_in::Column::Id)),
            )
            .left_join(
                agent_sign_in::Entity,
                Expr::col((Entity, Column::AgentSignInId))
                    .equals((agent_sign_in::Entity, agent_sign_in::Column::Id)),
            )
            .left_join(
                session::Entity,
                Expr::col((Entity, Column::SessionId))
                    .equals((session::Entity, session::Column::Id)),
            )
            .and_where(Expr::col((Entity, Column::ExpiresAt)).lte(stored_time(now)?))
            .order_by((Entity, Column::Id), Order::Asc)
            .limit(limit)
            .take();
        if let Some(after) = after {
            query.and_where(Expr::col((Entity, Column::Id)).gt(after));
        }
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
            .collect()
    }

    pub async fn person_history_page(
        &self,
        now: i64,
        last_used_before: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        let now_time = stored_time(now)?;
        let idle_time = stored_time(last_used_before)?;
        let filter = Expr::col((person_sign_in::Entity, person_sign_in::Column::ExpiresAt))
            .lte(now_time)
            .or(
                Expr::col((person_sign_in::Entity, person_sign_in::Column::LastUsedAt))
                    .lte(idle_time),
            );
        self.parent_history_page(
            (
                Column::PersonSignInId,
                person_sign_in::Entity,
                person_sign_in::Column::AccountId,
                person_sign_in::Column::Id,
            ),
            filter,
            (after, limit),
        )
        .await
    }

    pub async fn agent_history_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        let filter = Expr::col((
            agent_sign_in::Entity,
            agent_sign_in::Column::RefreshExpiresAt,
        ))
        .lte(stored_time(now)?);
        self.parent_history_page(
            (
                Column::AgentSignInId,
                agent_sign_in::Entity,
                agent_sign_in::Column::AccountId,
                agent_sign_in::Column::Id,
            ),
            filter,
            (after, limit),
        )
        .await
    }

    pub async fn clearable_agent_successor_page(
        &self,
        cutoff: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        self.parent_history_page(
            (
                Column::AgentSignInId,
                agent_sign_in::Entity,
                agent_sign_in::Column::AccountId,
                agent_sign_in::Column::Id,
            ),
            clearable_successor_filter(cutoff)?,
            (after, limit),
        )
        .await
    }

    pub async fn clearable_person_successor_page(
        &self,
        cutoff: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        self.parent_history_page(
            (
                Column::PersonSignInId,
                person_sign_in::Entity,
                person_sign_in::Column::AccountId,
                person_sign_in::Column::Id,
            ),
            clearable_successor_filter(cutoff)?,
            (after, limit),
        )
        .await
    }

    pub async fn clearable_session_successor_page(
        &self,
        cutoff: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        self.parent_history_page(
            (
                Column::SessionId,
                session::Entity,
                session::Column::AccountId,
                session::Column::Id,
            ),
            clearable_successor_filter(cutoff)?,
            (after, limit),
        )
        .await
    }

    async fn parent_history_page<P>(
        &self,
        (fk_col, parent_entity, account_col, id_col): (
            Column,
            P,
            impl Iden + 'static,
            impl Iden + Copy + 'static,
        ),
        filter: SimpleExpr,
        (after, limit): (Option<Uuid>, u64),
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr>
    where
        P: Iden + Copy + 'static,
    {
        let mut query = Query::select()
            .column((Entity, Column::Id))
            .column((parent_entity, account_col))
            .column((parent_entity, id_col))
            .from(Entity)
            .inner_join(
                parent_entity,
                Expr::col((Entity, fk_col)).equals((parent_entity, id_col)),
            )
            .and_where(filter)
            .order_by((Entity, Column::Id), Order::Asc)
            .limit(limit)
            .take();
        if let Some(after) = after {
            query.and_where(Expr::col((Entity, Column::Id)).gt(after));
        }
        self.connection
            .query_all(&query)
            .await?
            .into_iter()
            .map(|row| {
                Ok((
                    row.try_get_by_index(0)?,
                    row.try_get_by_index(1)?,
                    row.try_get_by_index(2)?,
                ))
            })
            .collect()
    }

    pub async fn delete_expired_by_ids(&self, ids: &[Uuid], now: i64) -> Result<Vec<Uuid>, DbErr> {
        delete_matching_ids::<Entity>(
            self.connection,
            Column::Id,
            ids,
            Column::ExpiresAt.lte(stored_time(now)?),
            |row| row.id,
        )
        .await
    }

    pub async fn delete_for_person_sign_ins(
        &self,
        ids: &[Uuid],
        parent_ids: &[Uuid],
    ) -> Result<Vec<Uuid>, DbErr> {
        if parent_ids.is_empty() {
            return Ok(Vec::new());
        }
        delete_matching_ids::<Entity>(
            self.connection,
            Column::Id,
            ids,
            Column::PersonSignInId.is_in(parent_ids.iter().copied()),
            |row| row.id,
        )
        .await
    }

    pub async fn delete_for_agent_sign_ins(
        &self,
        ids: &[Uuid],
        parent_ids: &[Uuid],
    ) -> Result<Vec<Uuid>, DbErr> {
        if parent_ids.is_empty() {
            return Ok(Vec::new());
        }
        delete_matching_ids::<Entity>(
            self.connection,
            Column::Id,
            ids,
            Column::AgentSignInId.is_in(parent_ids.iter().copied()),
            |row| row.id,
        )
        .await
    }

    pub async fn delete_by_sessions(&self, session_ids: &[Uuid]) -> Result<(), DbErr> {
        if session_ids.is_empty() {
            return Ok(());
        }
        Entity::delete_many()
            .filter(Column::SessionId.is_in(session_ids.iter().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn delete_by_agent_sign_ins(&self, parent_ids: &[Uuid]) -> Result<(), DbErr> {
        if parent_ids.is_empty() {
            return Ok(());
        }
        for chunk in parent_ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            Entity::delete_many()
                .filter(Column::AgentSignInId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn delete_by_person_sign_ins(&self, parent_ids: &[Uuid]) -> Result<(), DbErr> {
        if parent_ids.is_empty() {
            return Ok(());
        }
        for chunk in parent_ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            Entity::delete_many()
                .filter(Column::PersonSignInId.is_in(chunk.iter().copied()))
                .exec(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn clear_agent_successors(
        &self,
        ids: &[Uuid],
        parent_ids: &[Uuid],
        cutoff: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        self.clear_successors_for_parent(Column::AgentSignInId, ids, parent_ids, cutoff)
            .await
    }

    pub async fn clear_person_successors(
        &self,
        ids: &[Uuid],
        parent_ids: &[Uuid],
        cutoff: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        self.clear_successors_for_parent(Column::PersonSignInId, ids, parent_ids, cutoff)
            .await
    }

    pub async fn clear_session_successors(
        &self,
        ids: &[Uuid],
        parent_ids: &[Uuid],
        cutoff: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        self.clear_successors_for_parent(Column::SessionId, ids, parent_ids, cutoff)
            .await
    }

    async fn clear_successors_for_parent(
        &self,
        fk_col: Column,
        ids: &[Uuid],
        parent_ids: &[Uuid],
        cutoff: i64,
    ) -> Result<Vec<Uuid>, DbErr> {
        if ids.is_empty() || parent_ids.is_empty() {
            return Ok(Vec::new());
        }
        let cutoff = stored_time(cutoff)?;
        let mut cleared = Vec::new();
        for chunk in ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let rows = Entity::update_many()
                .col_expr(
                    Column::EncryptedSuccessor,
                    Expr::value(Option::<Vec<u8>>::None),
                )
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .filter(fk_col.is_in(parent_ids.iter().copied()))
                .filter(Column::EncryptedSuccessor.is_not_null())
                .filter(Column::RotatedAt.lte(cutoff))
                .exec_with_returning(self.connection)
                .await?;
            cleared.extend(rows.into_iter().map(|row| row.id));
        }
        cleared.sort_unstable();
        Ok(cleared)
    }
}

fn clearable_successor_filter(cutoff: i64) -> Result<SimpleExpr, DbErr> {
    Ok(Expr::col((Entity, Column::EncryptedSuccessor))
        .is_not_null()
        .and(Expr::col((Entity, Column::RotatedAt)).lte(stored_time(cutoff)?)))
}
