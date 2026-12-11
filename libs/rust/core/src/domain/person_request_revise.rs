use sea_orm::{ActiveModelTrait, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;

use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::space_knowledge_proposal;
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeRepository, PersonRequestRepository,
};
use crate::{CallTarget, Caller, TargetKind, Write, WriteOperation};

use super::key::{ItemRef, KeyKind};
use super::knowledge::ensure_name_available;
use super::person_request_apply::lock_parent_child;
use super::person_requests::{person_request_result, unknown_request};
use super::time::now_millis;
use super::{
    KnowledgeChanges, PersonRequest, PersonRequestError, PersonRequestRevision, SpaceAccessError,
    SpaceIdentity,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RevisedPersonRequest {
    #[serde(flatten)]
    pub person_request: PersonRequest,
    pub proposal_id: String,
    pub was_outdated: bool,
}

pub async fn revise_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    key: &str,
    revision: PersonRequestRevision,
) -> Result<RevisedPersonRequest, PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RevisePersonRequest,
            CallTarget::Space(space),
        )
        .await??;
    let (request, _) = revise_in_space(
        write,
        caller,
        space,
        ItemRef::parse(KeyKind::Request, key),
        revision,
    )
    .await?;
    Ok(request)
}

/// Revises only the named child of a reachable request; an unknown parent/child pair answers `NotFound`.
pub async fn revise_person_request_by_id(
    write: &mut Write<'_>,
    caller: &Caller,
    request_id: &str,
    revision: PersonRequestRevision,
) -> Result<(RevisedPersonRequest, SpaceIdentity), PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RevisePersonRequest,
            CallTarget::Object(TargetKind::Request, request_id),
        )
        .await??;
    write
        .handle()
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let space = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .space_of(&caller.tenant_id, request_id)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    revise_in_space(
        write,
        caller,
        &space.to_string(),
        ItemRef::Id(request_id),
        revision,
    )
    .await
    .map_err(unknown_request)
}

async fn revise_in_space(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
    revision: PersonRequestRevision,
) -> Result<(RevisedPersonRequest, SpaceIdentity), PersonRequestError> {
    let PersonRequestRevision {
        proposal_id,
        changes,
    } = revision;
    let (parent, proposal, identity, _) =
        lock_parent_child(write, caller, space, item, &proposal_id).await?;
    if Some(proposal.requested_by) != stored_id(&caller.person_id) {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    if proposal.action == "delete" && changes.is_some() {
        return Err(super::KnowledgeInputError::NoChanges.into());
    }
    let (proposal, was_outdated) = refresh_proposal(write, caller, proposal, changes).await?;
    let mut refs = object_refs("request", parent.id, Some(parent.space_id));
    refs.version = Some(proposal.revision);
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(proposal.into_active_model().reset_all())
        .await?;
    let result = person_request_result(
        caller,
        write.handle(),
        &parent.space_id.to_string(),
        ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    write.record_metadata(
        WriteOperation::RevisePersonRequest,
        &caller.tenant_id,
        vec![refs],
        [("proposal_id".to_owned(), serde_json::json!(proposal_id))].into(),
    );
    Ok((
        RevisedPersonRequest {
            person_request: result,
            proposal_id: proposal_id.clone(),
            was_outdated,
        },
        identity,
    ))
}

async fn refresh_proposal(
    write: &Write<'_>,
    caller: &Caller,
    mut proposal: space_knowledge_proposal::Model,
    changes: Option<KnowledgeChanges>,
) -> Result<(space_knowledge_proposal::Model, bool), PersonRequestError> {
    let knowledge = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build();
    let entry = knowledge
        .lock_by_id(&proposal.knowledge_id.to_string())
        .await?
        .ok_or(super::KnowledgeError::NotFound)?;
    let was_outdated = proposal.action != "create"
        && (proposal.base_version != entry.latest_version
            || proposal.base_name.as_ref() != Some(&entry.name));
    if proposal.action != "create" {
        proposal.base_version = entry.latest_version;
        proposal.base_name = Some(entry.name.clone());
    }
    if let Some(changes) = changes {
        proposal.new_name = changes.name.or(proposal.new_name);
        proposal.new_summary = changes.summary.or(proposal.new_summary);
        proposal.new_content = changes.content.or(proposal.new_content);
    }
    if proposal.action == "create"
        && let Some(name) = &proposal.new_name
    {
        ensure_name_available(
            write.transaction(),
            &proposal.space_id.to_string(),
            name,
            Some(&entry.id.to_string()),
        )
        .await?;
        let mut entry = entry.into_active_model();
        entry.name = Set(name.clone());
        entry.name_key = Set(Some(name.to_lowercase()));
        entry.updated_at = Set(stored_time(now_millis()?)?);
        knowledge.update(entry).await?;
    }
    proposal.revision = proposal
        .revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Proposal revision exhausted"))?;
    proposal.revised_by = Some(require_stored_id(&caller.person_id)?);
    proposal.reviser_agent_name = caller.agent_name.clone();
    proposal.revised_at = Some(stored_time(now_millis()?)?);
    Ok((proposal, was_outdated))
}
