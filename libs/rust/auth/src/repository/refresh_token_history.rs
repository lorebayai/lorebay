use sea_orm::sea_query::{Expr, ExprTrait, Func, Order, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, QueryFilter,
    QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::delete_matching_ids;
use crate::domain::stored::stored_time;
use crate::entity::refresh_token_history::{ActiveModel, Column, Entity, Model};
use crate::entity::{agent_sign_in, person_sign_in, session};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ClearableParent {
    AgentSignIn(Uuid),
    PersonSignIn(Uuid),
    Session(Uuid),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct ClearableSuccessor {
    pub history_id: Uuid,
    pub account_id: Uuid,
    pub parent: ClearableParent,
}

pub(crate) struct ClearSuccessors<'a> {
    pub ids: &'a [Uuid],
    pub agent_ids: &'a [Uuid],
    pub person_ids: &'a [Uuid],
    pub session_ids: &'a [Uuid],
    pub cutoff: i64,
}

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

    pub async fn clearable_successor_page(
        &self,
        cutoff: i64,
        limit: u64,
    ) -> Result<Vec<ClearableSuccessor>, DbErr> {
        let rows = Entity::find()
            .select_only()
            .column(Column::Id)
            .column(Column::AgentSignInId)
            .column(Column::PersonSignInId)
            .column(Column::SessionId)
            .column_as(agent_sign_in::Column::AccountId, "agent_account_id")
            .column_as(person_sign_in::Column::AccountId, "person_account_id")
            .column_as(session::Column::AccountId, "session_account_id")
            .left_join(agent_sign_in::Entity)
            .left_join(person_sign_in::Entity)
            .left_join(session::Entity)
            .filter(Column::EncryptedSuccessor.is_not_null())
            .filter(Column::RotatedAt.lte(stored_time(cutoff)?))
            .order_by_asc(Column::Id)
            .limit(limit)
            .into_tuple::<(
                Uuid,
                Option<Uuid>,
                Option<Uuid>,
                Option<Uuid>,
                Option<Uuid>,
                Option<Uuid>,
                Option<Uuid>,
            )>()
            .all(self.connection)
            .await?;
        Ok(rows.into_iter().filter_map(into_clearable_successor).collect())
    }

    pub async fn clear_successors_for_parents(
        &self,
        clear: ClearSuccessors<'_>,
    ) -> Result<u64, DbErr> {
        if clear.ids.is_empty()
            || (clear.agent_ids.is_empty()
                && clear.person_ids.is_empty()
                && clear.session_ids.is_empty())
        {
            return Ok(0);
        }
        let mut parent_match = Condition::any();
        if !clear.agent_ids.is_empty() {
            parent_match = parent_match.add(Column::AgentSignInId.is_in(clear.agent_ids.iter().copied()));
        }
        if !clear.person_ids.is_empty() {
            parent_match = parent_match.add(Column::PersonSignInId.is_in(clear.person_ids.iter().copied()));
        }
        if !clear.session_ids.is_empty() {
            parent_match = parent_match.add(Column::SessionId.is_in(clear.session_ids.iter().copied()));
        }
        let cutoff = stored_time(clear.cutoff)?;
        let mut cleared = 0_u64;
        for chunk in clear.ids.chunks(super::session::SESSION_ID_BATCH_SIZE) {
            let result = Entity::update_many()
                .col_expr(Column::EncryptedSuccessor, Expr::value(Option::<Vec<u8>>::None))
                .filter(Column::Id.is_in(chunk.iter().copied()))
                .filter(parent_match.clone())
                .filter(Column::EncryptedSuccessor.is_not_null())
                .filter(Column::RotatedAt.lte(cutoff))
                .exec(self.connection)
                .await?;
            cleared = cleared.saturating_add(result.rows_affected);
        }
        Ok(cleared)
    }
}

type ClearableTuple = (
    Uuid,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
    Option<Uuid>,
);

fn into_clearable_successor(row: ClearableTuple) -> Option<ClearableSuccessor> {
    let (
        history_id,
        agent_id,
        person_id,
        session_id,
        agent_account,
        person_account,
        session_account,
    ) = row;
    if let (Some(id), Some(account_id)) = (agent_id, agent_account) {
        Some(ClearableSuccessor {
            history_id,
            account_id,
            parent: ClearableParent::AgentSignIn(id),
        })
    } else if let (Some(id), Some(account_id)) = (person_id, person_account) {
        Some(ClearableSuccessor {
            history_id,
            account_id,
            parent: ClearableParent::PersonSignIn(id),
        })
    } else if let (Some(id), Some(account_id)) = (session_id, session_account) {
        Some(ClearableSuccessor {
            history_id,
            account_id,
            parent: ClearableParent::Session(id),
        })
    } else {
        None
    }
}
