use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::insert_batched;
use crate::entity::space_goal_round_found::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalRoundFoundRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalRoundFoundRepository<'_, C> {
    pub async fn insert_many(&self, rows: Vec<ActiveModel>) -> Result<(), DbErr> {
        insert_batched::<Entity, _>(self.connection, rows).await
    }
}

impl<C: ConnectionTrait> GoalRoundFoundRepository<'_, C> {
    pub async fn for_rounds(&self, ids: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        Entity::find()
            .filter(Column::RoundId.is_in(ids.iter().copied()))
            .order_by_asc(Column::Position)
            .all(self.connection)
            .await
    }
}
