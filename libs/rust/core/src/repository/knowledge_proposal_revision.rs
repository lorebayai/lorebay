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
    pub async fn insert_many(&self, rows: Vec<revision::Model>) -> Result<(), DbErr> {
        if rows.is_empty() {
            return Ok(());
        }
        revision::Entity::insert_many(rows.into_iter().map(IntoActiveModel::into_active_model))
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
