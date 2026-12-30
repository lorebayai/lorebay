use sea_orm::QueryTrait;
use sea_orm::prelude::DateTimeWithTimeZone;
use std::collections::{HashMap, HashSet};

use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, Condition, ConnectionTrait, DbErr, EntityTrait, JoinType,
    QueryFilter, QueryOrder, QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{GoalPursuitRepository, TaskRepository, unique_uuids};
use crate::entity::space_goal_plan::{ActiveModel, Column, Entity, Model};
use crate::entity::{
    space_checkpoint, space_goal_plan_drop, space_goal_plan_item, space_goal_plan_item_check,
    space_goal_plan_milestone, space_goal_pursuit, space_task, space_task_result,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPlanRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalPlanRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(goals).chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::GoalId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::GoalId)
                    .order_by_asc(Column::Number)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn by_ids(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let ids = unique_uuids(ids);
        let mut rows = Vec::new();
        for chunk in ids.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::Id.is_in(chunk.iter().copied()))
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn serving_checks(
        &self,
        tenant: Uuid,
        goals: &[(Uuid, i64)],
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<(Uuid, Uuid, i64)>, DbErr> {
        use crate::entity::{
            space_goal_check as check, space_goal_plan as plan, space_goal_plan_item as plan_item,
            space_goal_term_check as term_check,
        };
        let mut terms = Condition::any();
        for &(goal, version) in goals {
            terms = terms.add(
                term_check::Column::GoalId
                    .eq(goal)
                    .and(term_check::Column::Version.eq(version)),
            );
        }
        space_goal_plan_item_check::Entity::find()
            .select_only()
            .column(space_goal_plan_item_check::Column::TaskId)
            .column(check::Column::GoalId)
            .column(check::Column::Number)
            .distinct()
            .join(
                JoinType::InnerJoin,
                space_goal_plan_item_check::Relation::SpaceGoalCheck.def(),
            )
            .join(
                JoinType::InnerJoin,
                check::Relation::SpaceGoalTermCheck.def(),
            )
            .join(
                JoinType::InnerJoin,
                space_goal_plan_item_check::Relation::SpaceGoalPlanItem.def(),
            )
            .join(
                JoinType::InnerJoin,
                plan_item::Relation::SpaceGoalPlan.def(),
            )
            .filter(terms)
            .filter(check::Column::TenantId.eq(tenant))
            .filter(space_goal_plan_item_check::Column::Verifies.eq(false))
            .apply_if(through, |q, at| q.filter(plan::Column::CreatedAt.lte(at)))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn latest_for_goal(&self, goal: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .order_by_desc(Column::Number)
            .one(self.connection)
            .await
    }

    pub async fn at_number(&self, goal: Uuid, number: i64) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::Number.eq(number))
            .one(self.connection)
            .await
    }

    pub async fn for_goals(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let goals = super::unique_uuids(goals);
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::GoalId.is_in(goals))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn latest_for_goals(&self, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let goals = unique_uuids(goals);
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        let later = Alias::new("later");
        let other = |column| Expr::col((later.clone(), column));
        let newer = Query::select()
            .expr(Expr::val(1))
            .from_as(Entity, later.clone())
            .and_where(other(Column::GoalId).equals((Entity, Column::GoalId)))
            .and_where(other(Column::Number).gt(Expr::col((Entity, Column::Number))))
            .to_owned();
        let mut rows = Vec::new();
        for chunk in goals.chunks(super::RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::GoalId.is_in(chunk.iter().copied()))
                    .filter(Expr::exists(newer.clone()).not())
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }

    pub async fn used_milestone_numbers(&self, goal: Uuid) -> Result<Vec<i64>, DbErr> {
        space_goal_plan_milestone::Entity::find()
            .select_only()
            .column(space_goal_plan_milestone::Column::Number)
            .distinct()
            .join(
                JoinType::InnerJoin,
                space_goal_plan_milestone::Relation::SpaceGoalPlan.def(),
            )
            .filter(Column::GoalId.eq(goal))
            .into_tuple()
            .all(self.connection)
            .await
    }

    pub async fn delete_task_references(&self, task_id: Uuid) -> Result<(), DbErr> {
        space_goal_plan_item::Entity::update_many()
            .col_expr(
                space_goal_plan_item::Column::FollowsUpId,
                Expr::value(Option::<Uuid>::None),
            )
            .filter(space_goal_plan_item::Column::FollowsUpId.eq(task_id))
            .exec(self.connection)
            .await?;
        space_goal_plan_drop::Entity::delete_many()
            .filter(space_goal_plan_drop::Column::TaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        space_goal_plan_item_check::Entity::delete_many()
            .filter(space_goal_plan_item_check::Column::TaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        space_goal_plan_item::Entity::delete_many()
            .filter(space_goal_plan_item::Column::TaskId.eq(task_id))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    /// Returns active pursuits for tasks held by their goal's current plan.
    pub async fn current_plan_pursuers(
        &self,
        goal_tasks: &[(Uuid, Uuid)],
    ) -> Result<HashMap<Uuid, space_goal_pursuit::Model>, DbErr> {
        if goal_tasks.is_empty() {
            return Ok(HashMap::new());
        }
        let goals = unique_uuids(&goal_tasks.iter().map(|&(g, _)| g).collect::<Vec<_>>());
        let pursuits: HashMap<_, _> = GoalPursuitRepository::builder()
            .connection(self.connection)
            .build()
            .latest_for(&goals)
            .await?
            .into_iter()
            .filter(|pursuit| pursuit.ended_at.is_none())
            .map(|pursuit| (pursuit.goal_id, pursuit))
            .collect();
        if pursuits.is_empty() {
            return Ok(HashMap::new());
        }
        let pursued_goals: Vec<_> = pursuits.keys().copied().collect();
        let plans = self.latest_for_goals(&pursued_goals).await?;
        if plans.is_empty() {
            return Ok(HashMap::new());
        }
        let plan_goals: HashMap<_, _> = plans.iter().map(|p| (p.id, p.goal_id)).collect();
        let plan_ids: Vec<_> = plans.iter().map(|p| p.id).collect();
        let task_ids = unique_uuids(&goal_tasks.iter().map(|&(_, t)| t).collect::<Vec<_>>());
        let items: Vec<(Uuid, Uuid)> = space_goal_plan_item::Entity::find()
            .select_only()
            .column(space_goal_plan_item::Column::PlanId)
            .column(space_goal_plan_item::Column::TaskId)
            .filter(space_goal_plan_item::Column::PlanId.is_in(plan_ids))
            .filter(space_goal_plan_item::Column::TaskId.is_in(task_ids))
            .into_tuple()
            .all(self.connection)
            .await?;
        let held: HashSet<_> = items
            .into_iter()
            .filter_map(|(plan_id, task_id)| Some((plan_goals.get(&plan_id).copied()?, task_id)))
            .collect();
        Ok(goal_tasks
            .iter()
            .filter(|pair| held.contains(pair))
            .filter_map(|&(goal_id, task_id)| Some((task_id, pursuits.get(&goal_id)?.clone())))
            .collect())
    }

    /// The `tasks` the latest plan leaves out while their last drop left them working, each with
    /// the agent whose revision dropped it.
    pub async fn left_out_agents(
        &self,
        goal_id: Uuid,
        tasks: &[Uuid],
    ) -> Result<HashMap<Uuid, Uuid>, DbErr> {
        if tasks.is_empty() {
            return Ok(HashMap::new());
        }
        let Some(latest) = self.latest_for_goal(goal_id).await? else {
            return Ok(HashMap::new());
        };
        let mut seen: HashSet<Uuid> = space_goal_plan_item::Entity::find()
            .select_only()
            .column(space_goal_plan_item::Column::TaskId)
            .filter(space_goal_plan_item::Column::PlanId.eq(latest.id))
            .filter(space_goal_plan_item::Column::TaskId.is_in(tasks.iter().copied()))
            .into_tuple()
            .all(self.connection)
            .await?
            .into_iter()
            .collect();
        let drops = space_goal_plan_drop::Entity::find()
            .select_only()
            .column(space_goal_plan_drop::Column::TaskId)
            .column(Column::AgentId)
            .column(space_goal_plan_drop::Column::Outcome)
            .join(
                JoinType::InnerJoin,
                space_goal_plan_drop::Relation::SpaceGoalPlan.def(),
            )
            .filter(Column::GoalId.eq(goal_id))
            .filter(space_goal_plan_drop::Column::TaskId.is_in(tasks.iter().copied()))
            .order_by_desc(Column::Number)
            .into_tuple::<(Uuid, Uuid, String)>()
            .all(self.connection)
            .await?;
        Ok(drops
            .into_iter()
            .filter(|(task, ..)| seen.insert(*task))
            .filter(|(.., outcome)| outcome == "left_out")
            .map(|(task, agent, _)| (task, agent))
            .collect())
    }

    /// For each `(agent_id, check_id)`, returns the lowest-numbered task serving `check_id` that `agent_id` worked.
    pub async fn claim_serving_tasks(
        &self,
        goal_id: Uuid,
        pairs: &[(Uuid, Uuid)],
    ) -> Result<HashMap<(Uuid, Uuid), space_task::Model>, DbErr> {
        if pairs.is_empty() {
            return Ok(HashMap::new());
        }
        let check_ids = unique_uuids(&pairs.iter().map(|&(_, check)| check).collect::<Vec<_>>());
        let agent_ids = unique_uuids(&pairs.iter().map(|&(agent, _)| agent).collect::<Vec<_>>());
        let serving: Vec<(Uuid, Uuid)> = space_goal_plan_item_check::Entity::find()
            .select_only()
            .column(space_goal_plan_item_check::Column::CheckId)
            .column(space_goal_plan_item_check::Column::TaskId)
            .join(
                JoinType::InnerJoin,
                space_goal_plan_item_check::Relation::SpaceGoalPlanItem.def(),
            )
            .join(
                JoinType::InnerJoin,
                space_goal_plan_item::Relation::SpaceGoalPlan.def(),
            )
            .filter(Column::GoalId.eq(goal_id))
            .filter(space_goal_plan_item_check::Column::CheckId.is_in(check_ids))
            .filter(space_goal_plan_item_check::Column::Verifies.eq(false))
            .into_tuple()
            .all(self.connection)
            .await?;
        if serving.is_empty() {
            return Ok(HashMap::new());
        }
        let task_ids = unique_uuids(&serving.iter().map(|&(_, task)| task).collect::<Vec<_>>());
        let tasks = TaskRepository::builder()
            .connection(self.connection)
            .build()
            .by_ids(&task_ids)
            .await?;
        let worked = self
            .worked_task_agents(&tasks, &task_ids, &agent_ids)
            .await?;
        let tasks: HashMap<Uuid, _> = tasks.into_iter().map(|task| (task.id, task)).collect();
        let mut by_pair = HashMap::new();
        for &(agent_id, check_id) in pairs {
            let lowest = serving
                .iter()
                .filter(|&&(c, t)| c == check_id && worked.contains(&(t, agent_id)))
                .filter_map(|&(_, t)| tasks.get(&t))
                .min_by_key(|task| task.number);
            if let Some(task) = lowest {
                by_pair.insert((agent_id, check_id), task.clone());
            }
        }
        Ok(by_pair)
    }

    async fn worked_task_agents(
        &self,
        tasks: &[space_task::Model],
        task_ids: &[Uuid],
        agent_ids: &[Uuid],
    ) -> Result<HashSet<(Uuid, Uuid)>, DbErr> {
        let mut worked = HashSet::new();
        for task in tasks {
            for agent in [task.agent_id, task.holder, task.lapsed_holder]
                .into_iter()
                .flatten()
            {
                if agent_ids.contains(&agent) {
                    worked.insert((task.id, agent));
                }
            }
        }
        for chunk in task_ids.chunks(super::RESULT_BATCH) {
            let checkpoints: Vec<(Uuid, Uuid)> = space_checkpoint::Entity::find()
                .select_only()
                .column(space_checkpoint::Column::TaskId)
                .column(space_checkpoint::Column::AgentId)
                .filter(space_checkpoint::Column::TaskId.is_in(chunk.iter().copied()))
                .filter(space_checkpoint::Column::AgentId.is_in(agent_ids.iter().copied()))
                .into_tuple()
                .all(self.connection)
                .await?;
            worked.extend(checkpoints);
            let results: Vec<(Uuid, Uuid)> = space_task_result::Entity::find()
                .select_only()
                .column(space_task_result::Column::TaskId)
                .column(space_task_result::Column::AgentId)
                .filter(space_task_result::Column::TaskId.is_in(chunk.iter().copied()))
                .filter(space_task_result::Column::AgentId.is_in(agent_ids.iter().copied()))
                .into_tuple()
                .all(self.connection)
                .await?;
            worked.extend(results);
        }
        Ok(worked)
    }
}

impl<C: ConnectionTrait> GoalPlanRepository<'_, C> {
    pub async fn history_through(
        &self,
        tenant: Uuid,
        goal: Uuid,
        through: Option<DateTimeWithTimeZone>,
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal))
            .apply_if(through, |q, at| q.filter(Column::CreatedAt.lte(at)))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
}
