use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, insert_batched, unique_uuids};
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

    pub async fn for_plans(&self, tenant: Uuid, plan_ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(plan_ids).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::PlanId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::PlanId)
                    .order_by_asc(Column::Number)
                    .order_by_asc(Column::CheckId)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
}
