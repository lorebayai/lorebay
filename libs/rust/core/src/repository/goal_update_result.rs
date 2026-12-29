use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_update_result::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalUpdateResultRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalUpdateResultRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        if !rows.is_empty() {
            Entity::insert_many(rows).exec(self.connection).await?;
        }
        Ok(())
    }
    pub async fn for_updates(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::UpdateId.is_in(ids.iter().copied()))
            .all(self.connection)
            .await
    }
    pub async fn for_update(&self, id: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::UpdateId.eq(id))
            .all(self.connection)
            .await
    }
}
