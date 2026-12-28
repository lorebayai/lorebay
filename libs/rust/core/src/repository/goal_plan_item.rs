use sea_orm::QueryTrait;
use sea_orm::prelude::DateTimeWithTimeZone;
use std::collections::{HashMap, HashSet};

use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, JoinType, QueryFilter, QueryOrder,
    QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{insert_batched, unique_uuids};
use crate::entity::space_goal_plan;
use crate::entity::space_goal_plan_item::{ActiveModel, Column, Entity, Model, Relation};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPlanItemRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalPlanItemRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, rows).await
    }

    pub async fn for_plan(&self, plan_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::PlanId.eq(plan_id))
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }

    pub async fn task_ids_for_plan(&self, plan_id: Uuid) -> Result<Vec<Uuid>, DbErr> {
        Entity::find()
            .select_only()
            .column(Column::TaskId)
            .filter(Column::PlanId.eq(plan_id))
            .into_tuple()
            .all(self.connection)
            .await
    }

    /// Which of `task_ids` appeared in any plan revision of `goal_id`.
    pub async fn tasks_held_in_goal(
        &self,
        goal_id: Uuid,
        task_ids: &[Uuid],
    ) -> Result<HashSet<Uuid>, DbErr> {
        let task_ids = unique_uuids(task_ids);
        let mut held = HashSet::new();
        for chunk in task_ids.chunks(super::RESULT_BATCH) {
            let rows: Vec<Uuid> = Entity::find()
                .select_only()
                .column(Column::TaskId)
                .distinct()
                .join(JoinType::InnerJoin, Relation::SpaceGoalPlan.def())
                .filter(space_goal_plan::Column::GoalId.eq(goal_id))
                .filter(Column::TaskId.is_in(chunk.iter().copied()))
                .into_tuple()
                .all(self.connection)
                .await?;
            held.extend(rows);
        }
        Ok(held)
    }

    /// The agent of the earliest plan revision in `goal_id` that held each task.
    pub async fn earliest_plan_agents(
        &self,
        goal_id: Uuid,
        task_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, Uuid>, DbErr> {
        let task_ids = unique_uuids(task_ids);
        let mut agents = HashMap::new();
        for chunk in task_ids.chunks(super::RESULT_BATCH) {
            let rows: Vec<(Uuid, Uuid)> = Entity::find()
                .select_only()
                .column(Column::TaskId)
                .column(space_goal_plan::Column::AgentId)
                .join(JoinType::InnerJoin, Relation::SpaceGoalPlan.def())
                .filter(space_goal_plan::Column::GoalId.eq(goal_id))
                .filter(Column::TaskId.is_in(chunk.iter().copied()))
                .order_by_asc(space_goal_plan::Column::Number)
                .into_tuple()
                .all(self.connection)
                .await?;
            for (task_id, agent_id) in rows {
                agents.entry(task_id).or_insert(agent_id);
            }
        }
        Ok(agents)
    }
}

impl<C: ConnectionTrait> GoalPlanItemRepository<'_, C> {
    pub async fn history_through(
        &self,
        (tenant, goal): (Uuid, Uuid),
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .join(JoinType::InnerJoin, Relation::SpaceGoalPlan.def())
            .filter(space_goal_plan::Column::TenantId.eq(tenant))
            .filter(space_goal_plan::Column::GoalId.eq(goal))
            .apply_if(through, |query, end| {
                query.filter(space_goal_plan::Column::CreatedAt.lte(end))
            })
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }
}
