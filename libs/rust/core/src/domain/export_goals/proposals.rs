use std::collections::HashMap;
use std::fmt::Write as _;

use anyhow::Result;
use lorebay_messages::{Value as MsgValue, message};
use lorebay_storage::ScopeKind;
use sea_orm::sea_query::Expr;
use sea_orm::{ColumnTrait, DatabaseTransaction, EntityTrait, QueryFilter, QueryOrder};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::{GoalExportBatch, TermsLevel, terms_wording_data};
use crate::domain::export_build::exportable;
use crate::domain::goals::Draft;
use crate::domain::key::{KeyKind, format_key};
use crate::entity::{space_goal_proposal_version as version, space_person_request as request};
use crate::messages;
use crate::repository::{GoalProposalVersionRepository, RESULT_BATCH, unique_uuids};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ExportProposal {
    pub request: request::Model,
    pub versions: Vec<ExportVersion>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct ExportVersion {
    pub row: version::Model,
    pub draft: Option<Draft>,
}

pub(super) async fn load(
    tx: &DatabaseTransaction,
    tenant: Uuid,
    goals: &[Uuid],
) -> Result<Vec<ExportProposal>> {
    if goals.is_empty() {
        return Ok(Vec::new());
    }
    let mut requests = Vec::new();
    for batch in unique_uuids(goals).chunks(RESULT_BATCH) {
        requests.extend(
            request::Entity::find()
                .filter(request::Column::TenantId.eq(tenant))
                .filter(request::Column::GoalId.is_in(batch.iter().copied()))
                .filter(request::Column::Kind.eq("goal_change"))
                .filter(exportable(
                    ScopeKind::Record,
                    Expr::col((request::Entity, request::Column::Id)),
                ))
                .order_by_asc(request::Column::GoalId)
                .order_by_asc(request::Column::CreatedAt)
                .order_by_asc(request::Column::Id)
                .all(tx)
                .await?,
        );
    }
    let ids: Vec<_> = requests.iter().map(|r| r.id).collect();
    let mut versions = HashMap::<_, Vec<_>>::new();
    for row in GoalProposalVersionRepository::builder()
        .connection(tx)
        .build()
        .for_requests(tenant, &ids)
        .await?
    {
        let draft = row.draft.clone().map(serde_json::from_value).transpose()?;
        versions
            .entry(row.request_id)
            .or_default()
            .push(ExportVersion { row, draft });
    }
    Ok(requests
        .into_iter()
        .map(|request| {
            let versions = versions.remove(&request.id).unwrap_or_default();
            ExportProposal { request, versions }
        })
        .collect())
}

fn proposal_key(row: &request::Model) -> String {
    row.number
        .map_or_else(|| row.id.to_string(), |n| format_key(KeyKind::Request, n))
}

impl GoalExportBatch {
    pub(super) fn proposal_data(&self, proposal: &ExportProposal) -> Value {
        json!({
            "request_id": proposal.request.id,
            "key": proposal_key(&proposal.request),
            "status": proposal.request.status,
            "versions": proposal.versions.iter().map(|version| self.proposal_version_data(version)).collect::<Vec<_>>(),
        })
    }

    fn proposal_keys(&self, draft: &Draft) -> HashMap<Uuid, String> {
        let mut keys = self.check_keys.clone();
        keys.extend(
            draft
                .identities
                .iter()
                .map(|id| (id.id, format_key(KeyKind::Check, id.number))),
        );
        keys
    }

    fn proposal_version_data(&self, version: &ExportVersion) -> Value {
        let row = &version.row;
        let terms = version.draft.as_ref().map(|draft| {
            terms_wording_data(&draft.terms, &draft.checks, &self.proposal_keys(draft))
        });
        json!({
            "version": row.version,
            "base_terms_version": row.base_terms_version,
            "terms": terms,
            "rationale": row.rationale,
            "drop_reason": row.drop_reason,
            "author_id": row.author_person_id,
            "author_agent_id": row.author_agent_id,
            "author_agent_name": row.author_agent_id.and_then(|id| self.agent(id)),
            "written_at": row.written_at,
        })
    }

    pub(super) fn write_proposals(
        &self,
        md: &mut String,
        proposals: &[ExportProposal],
    ) -> Result<()> {
        if !proposals.is_empty() {
            writeln!(md, "\n{}\n", msg!("export-goal-proposals"))?;
        }
        for proposal in proposals {
            for version in &proposal.versions {
                let heading = msg!(
                    "export-goal-proposal",
                    key = proposal_key(&proposal.request),
                    version = version.row.version.to_string(),
                    status = proposal.request.status.clone()
                );
                let author = self.author(version.row.author_person_id, version.row.author_agent_id);
                writeln!(
                    md,
                    "{heading}\n\n{author} · {}\n",
                    version.row.written_at.to_rfc3339()
                )?;
                self.write_proposal_version(md, version)?;
            }
        }
        Ok(())
    }

    fn write_proposal_version(&self, md: &mut String, version: &ExportVersion) -> Result<()> {
        if !version.row.rationale.is_empty() {
            writeln!(
                md,
                "{}\n",
                msg!(
                    "export-goal-proposal-rationale",
                    text = version.row.rationale.clone()
                )
            )?;
        }
        if let Some(draft) = &version.draft {
            writeln!(
                md,
                "{}\n",
                msg!(
                    "export-goal-proposal-title",
                    title = draft.terms.title.clone()
                )
            )?;
            self.write_terms_body(
                md,
                (&draft.terms, &draft.checks),
                &self.proposal_keys(draft),
                TermsLevel::Proposed,
            )?;
        } else {
            writeln!(md, "{}\n", msg!("export-goal-proposal-drop"))?;
            if let Some(reason) = &version.row.drop_reason {
                writeln!(
                    md,
                    "{}\n",
                    msg!("export-goal-proposal-drop-reason", text = reason.clone())
                )?;
            }
        }
        Ok(())
    }
}
