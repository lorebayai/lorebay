use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, JoinType, QueryFilter, QueryOrder,
    QuerySelect, RelationTrait,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, insert_batched, unique_uuids};
use crate::entity::space_goal_round;
use crate::entity::space_goal_round_decision::{ActiveModel, Column, Entity, Model, Relation};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalRoundDecisionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalRoundDecisionRepository<'_, C> {
    pub async fn latest(
        &self,
        goal: Uuid,
    ) -> Result<Vec<(Model, Option<space_goal_round::Model>)>, DbErr> {
        Entity::find()
            .filter(space_goal_round::Column::GoalId.eq(goal))
            .order_by_desc(Column::Number)
            .limit(5)
            .find_also_related(space_goal_round::Entity)
            .all(self.connection)
            .await
    }

    pub async fn dead_ends(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .join(JoinType::InnerJoin, Relation::SpaceGoalRound.def())
            .filter(space_goal_round::Column::GoalId.eq(goal))
            .filter(Column::DeadEnds.is_not_null())
            .order_by_desc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn for_goals(&self, goals: &[Uuid]) -> Result<Vec<(Uuid, Model)>, DbErr> {
        let goals = super::unique_uuids(goals);
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(space_goal_round::Column::GoalId.is_in(goals))
            .order_by_asc(Column::Number)
            .find_also_related(space_goal_round::Entity)
            .all(self.connection)
            .await
            .map(|rows| {
                rows.into_iter()
                    .filter_map(|(decision, round)| round.map(|r| (r.goal_id, decision)))
                    .collect()
            })
    }

    pub async fn for_goal_by_number(
        &self,
        goal: Uuid,
        number: i64,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .join(JoinType::InnerJoin, Relation::SpaceGoalRound.def())
            .filter(space_goal_round::Column::GoalId.eq(goal))
            .filter(Column::Number.eq(number))
            .one(self.connection)
            .await
    }

    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, rows).await
    }

    pub async fn for_rounds(&self, tenant: Uuid, rounds: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(rounds).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::RoundId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::RoundId)
                    .order_by_asc(Column::Position)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
}
