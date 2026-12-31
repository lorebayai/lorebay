use super::{RESULT_BATCH, unique_uuids};
use crate::entity::space_goal_proposal_version::Column;
use crate::entity::space_goal_proposal_version::{ActiveModel, Entity, Model};
use sea_orm::{
    ActiveModelTrait, ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QueryOrder,
};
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
    pub async fn for_requests(&self, tenant: Uuid, requests: &[Uuid]) -> Result<Vec<Model>, DbErr> {
        let mut rows = Vec::new();
        for batch in unique_uuids(requests).chunks(RESULT_BATCH) {
            rows.extend(
                Entity::find()
                    .filter(Column::TenantId.eq(tenant))
                    .filter(Column::RequestId.is_in(batch.iter().copied()))
                    .order_by_asc(Column::RequestId)
                    .order_by_asc(Column::Version)
                    .all(self.connection)
                    .await?,
            );
        }
        Ok(rows)
    }
    pub async fn at_version(&self, request: Uuid, version: i64) -> Result<Option<Model>, DbErr> {
        Entity::find_by_id((request, version))
            .one(self.connection)
            .await
    }
    pub async fn at_version_in(
        &self,
        requests: &[Uuid],
        version: i64,
    ) -> Result<Option<Model>, DbErr> {
        Entity::find()
            .filter(Column::RequestId.is_in(requests.iter().copied()))
            .filter(Column::Version.eq(version))
            .order_by_desc(Column::RequestId)
            .one(self.connection)
            .await
    }
}
