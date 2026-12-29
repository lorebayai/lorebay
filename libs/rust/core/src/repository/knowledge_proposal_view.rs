use std::collections::HashMap;

use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::OnConflict;
use sea_orm::{ColumnTrait, ConnectionTrait, DbErr, EntityTrait, QueryFilter, QuerySelect, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::id::primary_key;
use crate::entity::space_knowledge_proposal_view as view;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct KnowledgeProposalViewRepository<'a, C> {
    pub connection: &'a C,
}

impl<C: ConnectionTrait> KnowledgeProposalViewRepository<'_, C> {
    pub async fn upsert(
        &self,
        (tenant_id, person_id): (Uuid, Uuid),
        views: &[(Uuid, &str)],
        now: DateTimeWithTimeZone,
    ) -> Result<(), DbErr> {
        let mut unique = HashMap::with_capacity(views.len());
        for (proposal_id, proposal_hash) in views {
            unique.insert(*proposal_id, *proposal_hash);
        }
        let deduped: Vec<(Uuid, &str)> = unique.into_iter().collect();
        for chunk in deduped.chunks(super::RESULT_BATCH) {
            let models: Vec<view::ActiveModel> = chunk
                .iter()
                .map(|(proposal_id, proposal_hash)| view::ActiveModel {
                    id: Set(primary_key()),
                    tenant_id: Set(tenant_id),
                    proposal_id: Set(*proposal_id),
                    person_id: Set(person_id),
                    proposal_hash: Set((*proposal_hash).to_owned()),
                    created_at: Set(now),
                    updated_at: Set(now),
                })
                .collect();
            view::Entity::insert_many(models)
                .on_conflict(
                    OnConflict::columns([
                        view::Column::TenantId,
                        view::Column::ProposalId,
                        view::Column::PersonId,
                    ])
                    .update_columns([view::Column::ProposalHash, view::Column::UpdatedAt])
                    .to_owned(),
                )
                .exec_without_returning(self.connection)
                .await?;
        }
        Ok(())
    }

    pub async fn viewed_for(
        &self,
        tenant_id: Uuid,
        person_id: Uuid,
        proposal_ids: &[Uuid],
    ) -> Result<HashMap<Uuid, String>, DbErr> {
        let mut viewed = HashMap::new();
        for chunk in super::unique_uuids(proposal_ids).chunks(super::RESULT_BATCH) {
            let rows = view::Entity::find()
                .select_only()
                .column(view::Column::ProposalId)
                .column(view::Column::ProposalHash)
                .filter(view::Column::TenantId.eq(tenant_id))
                .filter(view::Column::PersonId.eq(person_id))
                .filter(view::Column::ProposalId.is_in(chunk.iter().copied()))
                .into_tuple::<(Uuid, String)>()
                .all(self.connection)
                .await?;
            viewed.extend(rows);
        }
        Ok(viewed)
    }
}
