use std::collections::BTreeMap;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query, SelectStatement};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, IntoActiveModel,
    QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{
    DepartureSpaces, RESULT_BATCH, agent_active_spaces, reader_spaces_within, unique_uuids,
};
use crate::StoredReason;
use crate::entity::space_goal_pursuit::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPursuitRepository<'a, C> {
    #[builder(default = None)]
    pub token_space: Option<Uuid>,
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalPursuitRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn update(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.update(self.connection).await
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

    /// Every pursuit the goal has had, ended ones included.
    pub async fn for_goal(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        self.for_goals(&[goal]).await
    }

    /// Every pursuit the given goals have had, ended ones included.
    pub async fn for_goals(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::GoalId.is_in(goals.iter().copied()))
            .all(self.connection)
            .await
    }

    /// Every pursuit the given goals have had in a tenant, in start order.
    pub async fn for_goals_in_tenant(
        &self,
        tenant: Uuid,
        goals: &[Uuid],
    ) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(goals).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::GoalId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::GoalId)
                    .order_by_asc(Column::StartedAt)
                    .order_by_asc(Column::Id)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    /// Reopens a pursuit that ended when its goal was prematurely confirmed.
    pub async fn reopen(&self, row: Model, at: DateTimeWithTimeZone) -> Result<Model, DbErr> {
        let mut active = row.into_active_model();
        active.ended_at = sea_orm::Set(None);
        active.end_reason = sea_orm::Set(None);
        active.end_reason_code = sea_orm::Set(None);
        active.end_reason_values = sea_orm::Set(None);
        active.updated_at = sea_orm::Set(at);
        active.update(self.connection).await
    }

    /// Each goal's active pursuit, or else the one that ended last.
    pub async fn latest_for(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let later = Alias::new("later");
        let other = |column| Expr::col((later.clone(), column));
        let row = |column| Expr::col((Entity, column));
        let started_later = other(Column::StartedAt)
            .gt(row(Column::StartedAt))
            .or(other(Column::StartedAt)
                .eq(row(Column::StartedAt))
                .and(other(Column::Id).gt(row(Column::Id))));
        let ended_later =
            other(Column::EndedAt)
                .gt(row(Column::EndedAt))
                .or(other(Column::EndedAt)
                    .eq(row(Column::EndedAt))
                    .and(started_later));
        // Server clocks disagree, so an active pursuit outranks every ended one, whatever its start.
        let active = other(Column::EndedAt)
            .is_null()
            .and(row(Column::EndedAt).is_not_null());
        let newer = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, later.clone())
            .and_where(other(Column::GoalId).equals((Entity, Column::GoalId)))
            .and_where(active.or(ended_later))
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
            .filter(Column::SpaceId.in_subquery(reader_spaces_within(person, self.token_space)))
            .filter(Column::SpaceId.in_subquery(agent_active_spaces(tenant, person, agent)))
            .into_tuple()
            .all(self.connection)
            .await
    }

    /// Agents currently pursuing a goal in the given spaces.
    pub async fn active_agent_ids(&self, spaces: &[Uuid]) -> Result<Vec<Uuid>, DbErr> {
        if spaces.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .select_only()
            .column(Column::AgentId)
            .distinct()
            .filter(Column::EndedAt.is_null())
            .filter(Column::SpaceId.is_in(spaces.iter().copied()))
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
        reasons: &BTreeMap<&StoredReason, Vec<Uuid>>,
        at: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        if reasons.is_empty() {
            return Ok(());
        }
        for batch in super::reason_batches(reasons) {
            Entity::update_many()
                .col_expr(
                    Column::EndReason,
                    super::grouped_reason(Column::Id, Column::EndReason, &batch, |reason| {
                        reason.columns().0.into()
                    }),
                )
                .col_expr(
                    Column::EndReasonCode,
                    super::grouped_reason(Column::Id, Column::EndReasonCode, &batch, |reason| {
                        reason.columns().1.into()
                    }),
                )
                .col_expr(
                    Column::EndReasonValues,
                    super::grouped_reason(Column::Id, Column::EndReasonValues, &batch, |reason| {
                        reason.columns().2.into()
                    }),
                )
                .col_expr(Column::EndedAt, Expr::value(at))
                .col_expr(Column::UpdatedAt, Expr::value(at))
                .filter(Column::Id.is_in(batch.values().flatten().copied()))
                .exec(self.connection)
                .await?;
        }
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

impl<C: ConnectionTrait> GoalPursuitRepository<'_, C> {
    pub async fn history_through(
        &self,
        (tenant, goal): (Uuid, Uuid),
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Model>, DbErr> {
        let mut query = Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal));
        if let Some(through) = through {
            query = query.filter(Column::StartedAt.lte(through));
        }
        query.all(self.connection).await
    }
}
