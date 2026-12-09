use sea_orm::sea_query::{Expr, ExprTrait, Func, Order, Query};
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
        let mut query = Query::select()
            .column((Entity, Column::Id))
            .column((person_sign_in::Entity, person_sign_in::Column::AccountId))
            .column((person_sign_in::Entity, person_sign_in::Column::Id))
            .from(Entity)
            .inner_join(
                person_sign_in::Entity,
                Expr::col((Entity, Column::PersonSignInId))
                    .equals((person_sign_in::Entity, person_sign_in::Column::Id)),
            )
            .and_where(
                Expr::col((person_sign_in::Entity, person_sign_in::Column::ExpiresAt))
                    .lte(now_time)
                    .or(
                        Expr::col((person_sign_in::Entity, person_sign_in::Column::LastUsedAt))
                            .lte(idle_time),
                    ),
            )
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

    pub async fn agent_history_page(
        &self,
        now: i64,
        after: Option<Uuid>,
        limit: u64,
    ) -> Result<Vec<(Uuid, Uuid, Uuid)>, DbErr> {
        let mut query = Query::select()
            .column((Entity, Column::Id))
            .column((agent_sign_in::Entity, agent_sign_in::Column::AccountId))
            .column((agent_sign_in::Entity, agent_sign_in::Column::Id))
            .from(Entity)
            .inner_join(
                agent_sign_in::Entity,
                Expr::col((Entity, Column::AgentSignInId))
                    .equals((agent_sign_in::Entity, agent_sign_in::Column::Id)),
            )
            .and_where(
                Expr::col((
                    agent_sign_in::Entity,
                    agent_sign_in::Column::RefreshExpiresAt,
                ))
                .lte(stored_time(now)?),
            )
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
}
