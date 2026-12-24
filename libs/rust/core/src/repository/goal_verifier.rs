use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_goal_verifier::{ActiveModel, Column, Entity, Model};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalVerifierRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalVerifierRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }

    pub async fn find(&self, goal: Uuid, agent: Uuid) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((goal, agent)).one(self.connection).await
    }

    /// The goal's verifying agents, in the order they joined.
    pub async fn for_goal(&self, goal: Uuid) -> Result<Vec<Model>, DbErr> {
        Entity::find()
            .filter(Column::GoalId.eq(goal))
            .order_by_asc(Column::CreatedAt)
            .order_by_asc(Column::AgentId)
            .all(self.connection)
            .await
    }
}
