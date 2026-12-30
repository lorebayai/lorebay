use sea_orm::QueryTrait;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{RESULT_BATCH, unique_uuids};
use crate::entity::space_goal_round::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalRoundRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalRoundRepository<'_, C> {
    pub async fn for_goals(&self, tenant: Uuid, goals: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(goals).chunks(RESULT_BATCH) {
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

    pub async fn count_since(&self, goal: Uuid, since: DateTimeWithTimeZone) -> Result<u64, DbErr> {
        use sea_orm::PaginatorTrait;
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .filter(Column::CreatedAt.gt(since))
            .count(self.connection)
            .await
    }

    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn by_id(&self, id: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id(id).one(self.connection).await
    }

    pub async fn latest_number(&self, goal: Uuid) -> Result<i64, DbErr> {
        Ok(Entity::find()
            .filter(Column::GoalId.eq(goal))
            .order_by_desc(Column::Number)
            .one(self.connection)
            .await?
            .map_or(0, |row| row.number))
    }

    pub async fn latest_for_pursuit(&self, pursuit: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::PursuitId.eq(pursuit))
            .order_by_desc(Column::Number)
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
}

impl<C: ConnectionTrait> GoalRoundRepository<'_, C> {
    pub async fn history_between(
        &self,
        (tenant, goal): (Uuid, Uuid),
        (after, through): (Option<DateTimeWithTimeZone>, Option<DateTimeWithTimeZone>),
    ) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::TenantId.eq(tenant))
            .filter(Column::GoalId.eq(goal))
            .apply_if(after, |q, at| q.filter(Column::CreatedAt.gt(at)))
            .apply_if(through, |q, at| q.filter(Column::CreatedAt.lte(at)))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::Id)
            .all(self.connection)
            .await
    }
}
