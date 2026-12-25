use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::insert_batched;
use crate::entity::space_goal_plan_milestone_check::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalPlanMilestoneCheckRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalPlanMilestoneCheckRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, rows).await
    }

    pub async fn for_plan(&self, plan_id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::PlanId.eq(plan_id))
            .order_by_asc(Column::Number)
            .order_by_asc(Column::CheckId)
            .all(self.connection)
            .await
    }
}
