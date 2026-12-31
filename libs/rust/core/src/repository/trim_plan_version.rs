use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder, QuerySelect,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::trim_plan_version::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TrimPlanVersionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> TrimPlanVersionRepository<'_, C> {
    pub async fn insert(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        super::insert_batched::<Entity, _>(self.connection, rows).await
    }

    pub async fn delete(&self, plan: Uuid) -> Result<(), DbErr> {
        Entity::delete_many()
            .filter(Column::PlanId.eq(plan))
            .exec(self.connection)
            .await?;
        Ok(())
    }

    pub async fn page(&self, plan: Uuid, cursor: i64, limit: u64) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::PlanId.eq(plan))
            .filter(Column::Position.gte(cursor))
            .order_by_asc(Column::Position)
            .limit(limit)
            .all(self.connection)
            .await
    }
}
