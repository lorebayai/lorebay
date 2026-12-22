use std::collections::BTreeMap;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SelectStatement};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{DepartureSpaces, agent_active_spaces, reader_active_spaces};
use crate::entity::space_goal_pursuit::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPursuitRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalPursuitRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::Id.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }

    /// The newest pursuit of each goal that has one.
    pub async fn latest_for(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let later = Alias::new("later");
        let started = Expr::col((later.clone(), Column::StartedAt));
        let same_time = started
            .clone()
            .eq(Expr::col((Entity, Column::StartedAt)))
            .and(Expr::col((later.clone(), Column::Id)).gt(Expr::col((Entity, Column::Id))));
        let newer = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, later.clone())
            .and_where(Expr::col((later, Column::GoalId)).equals((Entity, Column::GoalId)))
            .and_where(
                started
                    .gt(Expr::col((Entity, Column::StartedAt)))
                    .or(same_time),
            )
            .to_owned();
        Entity::find()
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .filter(Expr::exists(newer).not())
            .all(self.connection)
            .await
    }

    /// The spaces where an agent pursues a goal and both it and its sponsor are still members.
    pub async fn namespace_spaces(
        &self,
        tenant: Uuid,
        person: Uuid,
        agent: Uuid,
    ) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::SpaceId)
            .distinct()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::AgentId.eq(agent))
            .filter(Column::EndedAt.is_null())
            .filter(Column::SpaceId.in_subquery(reader_active_spaces(person)))
            .filter(Column::SpaceId.in_subquery(agent_active_spaces(agent)))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn current_for_agents(
        &self,
        spaces: DepartureSpaces<'_>,
        agents: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        if agents.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::EndedAt.is_null())
            .filter(spaces.filter(Column::TenantId, Column::SpaceId))
            .filter(Column::AgentId.is_in(agents.iter().copied()))
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }

    /// Ends the given pursuits, each group with its reason.
    pub async fn end(
        &self,
        reasons: &BTreeMap<&str, Vec<Uuid>>,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        if reasons.is_empty() {
            return Ok(());
        }
        Entity::update_many()
            .col_expr(
                Column::EndReason,
                super::grouped_reason(Column::Id, Column::EndReason, reasons),
            )
            .col_expr(Column::EndedAt, Expr::value(at))
            .col_expr(Column::UpdatedAt, Expr::value(at))
            .filter(Column::Id.is_in(reasons.values().flatten().copied()))
            .exec(self.connection)
            .await?;
        Ok(())
    }
}

/// The goals the agents pursue now.
pub(super) fn current_goals(agents: &[Uuid]) -> SelectStatement {
    Query::select()
        .column(Column::GoalId)
        .from(Entity)
        .and_where(Column::EndedAt.is_null())
        .and_where(Column::AgentId.is_in(agents.iter().copied()))
        .to_owned()
}
