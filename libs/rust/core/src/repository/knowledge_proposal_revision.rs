use sea_orm::{
    ColumnTrait, ConnectionTrait, DbErr, EntityTrait, IntoActiveModel, QueryFilter, QueryOrder,
    QuerySelect,
};
use typed_builder::TypedBuilder;

use crate::entity::{
    space_knowledge_proposal as proposal, space_knowledge_proposal_revision as revision,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalRevisionRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> KnowledgeProposalRevisionRepository<'_, C> {
    pub async fn insert(&self, row: revision::Model) -> Result<(), DbErr> {
        revision::Entity::insert(row.into_active_model())
            .exec_without_returning(self.connection)
            .await?;
        Ok(())
    }

    /// The proposal's kept revisions below `before`, newest first.
    pub async fn before(
        &self,
        proposal: &proposal::Model,
        before: i64,
        limit: u64,
    ) -> Result<Vec<revision::Model>, DbErr> {
        revision::Entity::find()
            .filter(revision::Column::ProposalId.eq(proposal.id))
            .filter(revision::Column::TenantId.eq(proposal.tenant_id))
            .filter(revision::Column::Revision.lt(before))
            .order_by_desc(revision::Column::Revision)
            .limit(limit)
            .all(self.connection)
            .await
    }
}
