use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;

use super::insert_batched;
use crate::entity::space_goal_round_found::{ActiveModel, Entity};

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
