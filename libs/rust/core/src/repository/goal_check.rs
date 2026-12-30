use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_check::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalCheckRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalCheckRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        super::insert_batched::<Entity, _>(self.connection, rows).await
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

    pub async fn for_goal(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }

    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let goals = super::unique_uuids(goals);
        if goals.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.is_in(goals))
            .order_by_asc(Column::Number)
            .all(self.connection)
            .await
    }
}
