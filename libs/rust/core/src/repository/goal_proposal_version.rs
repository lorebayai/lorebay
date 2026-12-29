use crate::entity::space_goal_proposal_version::{ActiveModel, Entity, Model};
use sea_orm::{ActiveModelTrait, ConnectionTrait, DbErr, EntityTrait};
use typed_builder::TypedBuilder;
use uuid::Uuid;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct GoalProposalVersionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> GoalProposalVersionRepository<'_, C> {
    pub async fn insert(&self, row: ActiveModel) -> Result<Model, DbErr> {
        row.insert(self.connection).await
    }
    pub async fn at_version(&self, request: Uuid, version: i64) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((request, version))
            .one(self.connection)
            .await
    }
}
