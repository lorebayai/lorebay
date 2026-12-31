use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::entity::space_knowledge_approval_outcome as outcome;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeApprovalOutcomeRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> KnowledgeApprovalOutcomeRepository<'_, C> {
    pub async fn insert_many(&self, models: Vec<outcome::ActiveModel>) -> Result<(), DbErr> {
        super::insert_batched::<outcome::Entity, _>(self.connection, models).await
    }

    pub async fn outcomes_for_run(
        &self,
        tenant_id: Uuid,
        space_id: Uuid,
        run_id: Uuid,
    ) -> Result<Vec<outcome::Model>, DbErr> {
        outcome::Entity::find()
            .filter(outcome::Column::TenantId.eq(tenant_id))
            .filter(outcome::Column::SpaceId.eq(space_id))
            .filter(outcome::Column::RunId.eq(run_id))
            .order_by_asc(outcome::Column::Position)
            .all(self.connection)
            .await
    }
}
