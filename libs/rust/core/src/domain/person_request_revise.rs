use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;

use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::{clean_changes, ensure_path_available};
use super::knowledge_input::stored_derived_display_name;
use super::person_request_apply::{LockedProposalChild, lock_parent_child};
use super::person_request_input::clean_rationale;
use super::person_request_list::proposal_outdated;
use super::person_request_revisions::revision_of;
use super::person_requests::{person_request_result, unknown_request};
use super::space_access::{READ_ROLES, check_space_membership};
use super::time::now_millis;
use super::{
    KnowledgeChanges, PersonRequest, PersonRequestError, PersonRequestRevision, SpaceAccessError,
    SpaceIdentity,
};
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{space_knowledge, space_knowledge_proposal, space_person_request};
use crate::operation::object_refs;
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeProposalRevisionRepository, KnowledgeRepository,
    PersonRequestRepository,
};
use crate::{CallTarget, Caller, TargetKind, TextSanitizer, Write, WriteOperation};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RevisedPersonRequest {
    #[serde(flatten)]
    pub person_request: PersonRequest,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub proposal_id: String,
    pub was_outdated: bool,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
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
    let observed_space =
        check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    let observed = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read(&observed_space.space.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    lorebay_http::record_write_target(Some(observed.id));
    if matches!(observed.kind.as_str(), "goal_proposal" | "goal_change") {
        return super::goals::revise_goal_request(write, caller, space, &observed, revision).await;
    }
    if revision.goal.is_some() {
        return Err(PersonRequestError::InvalidProposal);
    }
    revise_knowledge_request(write, caller, space, item, revision).await
}

async fn revise_knowledge_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
    revision: PersonRequestRevision,
) -> Result<(RevisedPersonRequest, SpaceIdentity), PersonRequestError> {
    let PersonRequestRevision {
        goal: _,
        proposal_id,
        changes,
        rationale,
    } = revision;
    let LockedProposalChild {
        mut parent,
        proposal,
        identity,
        entry,
        ..
    } = lock_parent_child(
        write,
        caller,
        space,
        item,
        (&proposal_id, WriteOperation::RevisePersonRequest, None),
    )
    .await?;
    check_revision_target(caller, &parent, (&proposal, &entry), changes.as_ref())?;
    let (parent_space_id, number) = parent_space_and_number(&parent)?;
    let mut sanitizer = TextSanitizer::new();
    let texts = clean_revision(
        write,
        caller,
        (changes, rationale),
        &mut sanitizer,
        (&proposal, &entry, number),
    )
    .await?;
    let (proposal, was_outdated) = refresh_proposal(write, caller, proposal, texts, &entry).await?;
    let version = Some(proposal.revision);
    persist_revised_proposal(
        write,
        caller,
        (&mut parent, parent_space_id),
        (proposal, &entry),
    )
    .await?;
    let result = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        Some(&parent_space_id.to_string()),
        ItemRef::Id(&parent.id.to_string()),
    )
    .await?;
    record_revision(write, caller, (&parent, parent_space_id, version));
    Ok((
        RevisedPersonRequest {
            person_request: result,
            removed: sanitizer.into_removals(),
            proposal_id: proposal_id.clone(),
            was_outdated,
        },
        identity,
    ))
}

type RevisionTexts = (Option<KnowledgeChanges>, Option<String>);

async fn clean_revision(
    write: &Write<'_>,
    caller: &Caller,
    (changes, rationale): RevisionTexts,
    sanitizer: &mut TextSanitizer,
    (proposal, entry, number): (
        &space_knowledge_proposal::Model,
        &space_knowledge::Model,
        i64,
    ),
) -> Result<RevisionTexts, PersonRequestError> {
    let changes =
        clean_revise_changes(write, (proposal, entry), changes, number, sanitizer).await?;
    let location = format!("{}'s proposal", format_key(KeyKind::Request, number));
    let limit = write.state().settings().core.texts.title;
    let rationale = rationale
        .map(|text| clean_rationale(caller, Some(text), sanitizer, &location, limit))
        .transpose()?
        .flatten();
    Ok((changes, rationale))
}

async fn persist_revised_proposal(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, parent_space_id): (&mut space_person_request::Model, uuid::Uuid),
    (proposal, entry): (space_knowledge_proposal::Model, &space_knowledge::Model),
) -> Result<(), PersonRequestError> {
    let proposal = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(proposal.into_active_model().reset_all())
        .await?;
    if super::knowledge_rules::is_rule_change(entry, &proposal) {
        super::request_routing::pass_rule_requests(
            write,
            &caller.tenant_id,
            parent_space_id,
            &mut [parent],
        )
        .await?;
    }
    Ok(())
}

fn parent_space_and_number(
    parent: &space_person_request::Model,
) -> Result<(uuid::Uuid, i64), PersonRequestError> {
    let space_id = parent
        .space_id
        .ok_or_else(|| anyhow::anyhow!("Proposal request has no space"))?;
    let number = parent
        .number
        .ok_or_else(|| anyhow::anyhow!("Proposal request has no key number"))?;
    Ok((space_id, number))
}

async fn clean_revise_changes(
    write: &Write<'_>,
    (proposal, entry): (&space_knowledge_proposal::Model, &space_knowledge::Model),
    changes: Option<KnowledgeChanges>,
    number: i64,
    sanitizer: &mut TextSanitizer,
) -> Result<Option<KnowledgeChanges>, PersonRequestError> {
    let Some(changes) = changes else {
        return Ok(None);
    };
    let location = format!("{}'s proposal", format_key(KeyKind::Request, number));
    let baseline = proposal_snapshot(write.transaction(), proposal, entry).await?;
    let texts = &write.state().settings().core.texts;
    Ok(Some(clean_changes(
        changes,
        sanitizer,
        &location,
        Some((Some(&baseline), texts)),
    )?))
}

pub(super) async fn proposal_snapshot(
    tx: &DatabaseTransaction,
    proposal: &space_knowledge_proposal::Model,
    entry: &space_knowledge::Model,
) -> Result<super::knowledge_rebase::EntrySnapshot, PersonRequestError> {
    let entry_snapshot = super::knowledge_rebase::EntrySnapshot::read(tx, entry).await?;
    Ok(super::knowledge_rebase::EntrySnapshot {
        version: proposal.base_version,
        path: proposal.new_path.clone().unwrap_or(entry_snapshot.path),
        display_name: if proposal.clear_display_name {
            None
        } else {
            proposal
                .new_display_name
                .clone()
                .or(entry_snapshot.display_name)
        },
        summary: proposal.new_summary.clone().or(entry_snapshot.summary),
        content: proposal.new_content.clone().or(entry_snapshot.content),
        file_ids: entry_snapshot.file_ids,
        rule: proposal.new_rule.unwrap_or(entry_snapshot.rule),
    })
}

fn check_revision_target(
    caller: &Caller,
    parent: &space_person_request::Model,
    (proposal, entry): (&space_knowledge_proposal::Model, &space_knowledge::Model),
    changes: Option<&KnowledgeChanges>,
) -> Result<(), PersonRequestError> {
    if parent.reverses_decision.is_some() {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    if Some(proposal.requested_by) != stored_id(&caller.person_id)
        || proposal.requester_agent_id != caller.agent_id()
    {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    if proposal.action == "delete" && changes.is_some() {
        return Err(super::KnowledgeInputError::NoChanges.into());
    }
    if proposal.action == "create" && changes.is_some_and(|changes| changes.rule.is_some()) {
        return Err(super::KnowledgeInputError::NotAccepted("rule").into());
    }
    // Re-aiming a stale change without new content would let approval undo unseen edits.
    if proposal.action == "change"
        && proposal_outdated(proposal, entry)
        && changes.is_none_or(|changes| changes.content.is_none())
    {
        let current_version = entry
            .latest_version
            .ok_or_else(|| anyhow::anyhow!("Changed entry has no version"))?;
        return Err(PersonRequestError::RevisionNeedsContent { current_version });
    }
    Ok(())
}

async fn refresh_proposal(
    write: &Write<'_>,
    caller: &Caller,
    mut proposal: space_knowledge_proposal::Model,
    (changes, rationale): RevisionTexts,
    entry: &space_knowledge::Model,
) -> Result<(space_knowledge_proposal::Model, bool), PersonRequestError> {
    KnowledgeProposalRevisionRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![revision_of(&proposal)])
        .await?;
    let was_outdated = proposal_outdated(&proposal, entry);
    if proposal.action != "create" {
        proposal.base_version = entry.latest_version;
        proposal.base_path = Some(entry.path.clone());
        proposal.base_display_name = entry.display_name.clone();
    }
    let refreshed = proposal.clone();
    if let Some(changes) = changes {
        apply_text_changes(&mut proposal, &changes);
        proposal.new_rule = changes.rule.or(proposal.new_rule);
    }
    // A reason belongs to the values it was written for.
    if rationale.is_some() || proposal != refreshed {
        proposal.rationale = rationale;
    }
    if proposal.action == "change" {
        super::knowledge_rules::check_proposal_rules_limit(
            write.transaction(),
            entry,
            proposal.new_rule,
            proposal.new_content.as_deref(),
            write.state().settings().core.texts.rules as u64,
        )
        .await?;
    }
    refresh_reserved_entry(write, &proposal, entry).await?;
    proposal.revision = proposal
        .revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Proposal revision exhausted"))?;
    proposal.revised_by = Some(require_stored_id(&caller.person_id)?);
    proposal.reviser_agent_id = caller.agent_id();
    proposal.revised_at = Some(stored_time(now_millis()?)?);
    proposal.held_edit = None;
    proposal.held_edit_by = None;
    Ok((proposal, was_outdated))
}

pub(super) fn apply_text_changes(
    proposal: &mut space_knowledge_proposal::Model,
    changes: &KnowledgeChanges,
) {
    if let Some(path) = &changes.path {
        proposal.new_path = Some(path.clone());
    }
    match &changes.display_name {
        super::DisplayNameChange::Keep => {}
        super::DisplayNameChange::Clear => {
            proposal.clear_display_name = true;
            proposal.new_display_name = None;
        }
        super::DisplayNameChange::Set(name) => {
            proposal.clear_display_name = false;
            proposal.new_display_name = Some(name.clone());
        }
    }
    if let Some(summary) = &changes.summary {
        proposal.new_summary = Some(summary.clone());
    }
    if let Some(content) = &changes.content {
        proposal.new_content = Some(content.clone());
    }
}

pub(super) async fn refresh_reserved_entry(
    write: &Write<'_>,
    proposal: &space_knowledge_proposal::Model,
    entry: &space_knowledge::Model,
) -> Result<(), PersonRequestError> {
    if proposal.action != "create" {
        return Ok(());
    }
    let next_path = proposal
        .new_path
        .as_deref()
        .ok_or_else(|| anyhow::anyhow!("Create proposal has no path"))?;
    ensure_path_available(
        write.transaction(),
        &proposal.space_id.to_string(),
        next_path,
        Some(&entry.id.to_string()),
    )
    .await?;
    let next_name = (!proposal.clear_display_name)
        .then(|| proposal.new_display_name.clone())
        .flatten();
    let next_derived = stored_derived_display_name(
        next_path,
        next_name.as_deref(),
        proposal.new_content.as_deref(),
    );
    let mut active = entry.clone().into_active_model();
    active.path = Set(next_path.to_owned());
    active.path_key = Set(Some(next_path.to_lowercase()));
    active.display_name = Set(next_name);
    active.derived_display_name = Set(next_derived);
    active.updated_at = Set(stored_time(now_millis()?)?);
    KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .update(active)
        .await?;
    Ok(())
}

fn record_revision(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, parent_space_id, version): (&space_person_request::Model, uuid::Uuid, Option<i64>),
) {
    let mut refs = object_refs("request", parent.id, Some(parent_space_id));
    refs.version = version;
    write.record(
        WriteOperation::RevisePersonRequest,
        &caller.tenant_id,
        vec![refs],
    );
}
