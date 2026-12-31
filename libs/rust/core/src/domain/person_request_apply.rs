use std::collections::{BTreeMap, BTreeSet};
use std::slice;

use futures_util::FutureExt;
use lorebay_messages::{Message, Value as MessageValue, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, IntoActiveModel, Set};
use serde_json::{Value, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::KnowledgeError;
use crate::domain::stored::{require_stored_id, stored_id, stored_time};
use crate::entity::{
    space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_version as version, space_person_request as person_request,
};
use crate::events::{
    KNOWLEDGE_APPROVED, KNOWLEDGE_DECLINED, KNOWLEDGE_DISMISSED, KNOWLEDGE_REMOVED,
    KNOWLEDGE_VIEWED, REQUEST_RESOLVED,
};
use crate::messages;
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    KnowledgeProposalRepository, KnowledgeProposalViewRepository, KnowledgeRepository,
    KnowledgeVersionRepository, PersonRequestRepository, PinLockRepository, RequestHoldRepository,
    TaskRepository,
};
use crate::{ActorChannel, CallTarget, Caller, CallerError, TextSanitizer, Write, WriteOperation};

use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::{
    SpaceWriteLock, append_version, apply_changes, check_changes_length, clean_changes,
    ensure_path_available, latest, next_version, readable_entries, record_entry_version,
};
use super::knowledge_files::{RemovedEntryFiles, removes_only_published_files};
use super::knowledge_hash::proposal_hash;
use super::knowledge_held_edit as held_edit;
use super::knowledge_input::{KnowledgeInputError, stored_derived_display_name};
use super::knowledge_rebase::{EntrySnapshot, rebase_open_proposals, stale_open_proposals};
use super::knowledge_rules::{check_proposal_rules_limit, is_rule_change};
use super::lock_tenant_for_write;
use super::people::people_names;
use super::person_request_events::request_event_metadata;
use super::person_request_input::validate_proposal_hash;
use super::person_request_list::{proposal_difference_for, proposal_outdated};
use super::person_request_revise::{proposal_snapshot, refresh_reserved_entry};
use super::person_request_revisions::revision_of;
use super::person_requests::{person_request_result, person_request_result_mode};
use super::pins::remove_entry_pins;
use super::request_decide::{HoldAction, decision_name, settle_held_voids};
use super::request_relays::{RelayAct, RelayContext, RelayTarget, kept_from_relay};
use super::request_routing::lock_request_space_with_lock;
use super::short_links::request_short_link;
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceRole, WRITE_ROLES, check_space_membership, tenant_space,
};
use super::spaces::SpaceIdentity;
use super::time::now_millis;
use super::{
    ApprovalEdit, DisplayNameChange, KnowledgeChanges, KnowledgeProposal, PersonRequest,
    PersonRequestError, PersonRequestPerson, PersonRequestRejection, SpaceAccessError, agent_only,
};
use crate::repository::KnowledgeProposalRevisionRepository;
use sea_orm::{ActiveModelTrait, EntityTrait};

#[derive(Clone, Debug)]
pub struct AppliedKnowledgeVersion {
    pub entry_id: String,
    pub version_id: String,
    pub version: i64,
    pub edited: bool,
    pub edited_by: Option<PersonRequestPerson>,
}

#[derive(Clone, Debug)]
pub enum ApprovePersonRequestOutcome {
    Done {
        request: Box<PersonRequest>,
        removed: Vec<String>,
        applied: Option<AppliedKnowledgeVersion>,
    },
    Waiting(StepUpWait),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StepUpWait {
    #[builder(default = None)]
    pub review: Option<Box<super::goals::EditReview>>,
    pub waiting_on: String,
    pub request_id: Option<String>,
    #[builder(default = None)]
    pub proposal_id: Option<String>,
    pub short_link: Option<String>,
    pub detail: Message,
    /// Where the person approves, when only their click in a browser is missing.
    #[builder(default = None)]
    pub destination: Option<String>,
    /// Sanitizer removal notices for a submitted edit before the browser approves it.
    #[builder(default = Vec::new())]
    pub removed: Vec<String>,
    /// True when only the step-up page takes this request's approval.
    #[builder(default = false)]
    pub step_up_page: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct LockedProposalChild {
    pub parent: person_request::Model,
    pub proposal: proposal::Model,
    pub identity: SpaceIdentity,
    pub entry: entry::Model,
    pub duplicate: Option<entry::Model>,
}

pub async fn approve_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
    (hash, quote): (String, Option<String>),
) -> Result<ApprovePersonRequestOutcome, PersonRequestError> {
    approve_person_request_with_edit(write, caller, space, proposal_id, (hash, quote, None)).await
}

pub async fn approve_person_request_with_edit(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
    (hash, quote, edit): (String, Option<String>, Option<ApprovalEdit>),
) -> Result<ApprovePersonRequestOutcome, PersonRequestError> {
    if edit.is_some() {
        caller.person()?;
    }
    write
        .begin_operation(
            caller,
            WriteOperation::ApprovePersonRequest,
            CallTarget::Space(space),
        )
        .await??;
    validate_proposal_hash(&hash)?;
    let edit_submitted = edit.is_some();
    let edit_has_content = edit.as_ref().is_some_and(ApprovalEdit::has_content);
    let (
        LockedProposalChild {
            parent,
            proposal: model,
            entry,
            ..
        },
        relay,
        needs_click,
    ) = Box::pin(decision_person_request(
        write,
        caller,
        space,
        proposal_id,
        DecisionArgs {
            operation: WriteOperation::ApprovePersonRequest,
            duplicate_of: None,
            quote,
            edit_has_content,
            allow_needs_click: edit_submitted,
        },
    ))
    .await?;
    let (cleaned_edit, edit_removed) = clean_approval_edit(edit, &parent, &model)?;
    let outcome = Box::pin(apply_bound_proposal(
        write,
        caller,
        (&parent, model, needs_click),
        entry,
        (&hash, cleaned_edit.as_ref(), edit_removed.clone()),
    ))
    .await?;
    Box::pin(finish_approval_outcome(
        write,
        caller,
        (parent, relay),
        (outcome, edit_removed),
    ))
    .await
}

async fn finish_approval_outcome(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, relay): (person_request::Model, Option<RelayContext>),
    (outcome, edit_removed): (BoundProposalApply, Vec<String>),
) -> Result<ApprovePersonRequestOutcome, PersonRequestError> {
    let (model, entry, spent_step_up) = match outcome {
        BoundProposalApply::Applied {
            proposal,
            entry,
            spent_step_up,
        } => (*proposal, *entry, spent_step_up),
        BoundProposalApply::Waiting(wait) => {
            return Ok(ApprovePersonRequestOutcome::Waiting(*wait));
        }
    };
    let (decision, mut removed_words, applied) = Box::pin(persist_approval(
        write,
        caller,
        (&parent, model),
        &entry,
        (relay.as_ref(), spent_step_up),
    ))
    .await?;
    removed_words.extend(edit_removed);
    let request = Box::pin(finish_decision(
        write,
        caller,
        parent,
        (WriteOperation::ApprovePersonRequest, decision, None),
        relay.is_some(),
    ))
    .await?;
    Ok(ApprovePersonRequestOutcome::Done {
        request: Box::new(request),
        removed: removed_words,
        applied: Some(applied),
    })
}

fn clean_approval_edit(
    edit: Option<ApprovalEdit>,
    parent: &person_request::Model,
    model: &proposal::Model,
) -> Result<(Option<KnowledgeChanges>, Vec<String>), PersonRequestError> {
    let Some(edit) = edit else {
        return Ok((None, Vec::new()));
    };
    if model.action == "delete" {
        return Err(KnowledgeInputError::NoChanges.into());
    }
    let number = parent.number.ok_or(PersonRequestError::NotFound)?;
    let mut sanitizer = TextSanitizer::new();
    let location = format!("{}'s proposal", format_key(KeyKind::Request, number));
    let cleaned = clean_changes(edit.into_changes(), &mut sanitizer, &location, None)?;
    Ok((Some(cleaned), sanitizer.into_removals()))
}

struct DecisionArgs<'a> {
    operation: WriteOperation,
    duplicate_of: Option<&'a super::KnowledgeTarget>,
    quote: Option<String>,
    edit_has_content: bool,
    allow_needs_click: bool,
}

fn record_approval(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    (entry, version_id, before_rule): (&entry::Model, Uuid, bool),
    (decision, action, removed, relayed, proposer, edited): (Uuid, String, bool, bool, Uuid, bool),
) {
    let mut refs = object_refs("knowledge", entry.id, Some(entry.space_id));
    refs.version = entry.latest_version;
    if let Some(record) = &mut refs.record {
        record.key = Some(format_key(KeyKind::Knowledge, entry.number));
    }
    let operation = WriteOperation::ApprovePersonRequest;
    let mut metadata = BTreeMap::from([
        ("decision".into(), json!(decision)),
        ("request".into(), json!(parent.id)),
        ("version_id".into(), json!(version_id)),
        ("action".into(), json!(action)),
        ("relayed".into(), json!(relayed)),
        ("edited".into(), json!(edited)),
        ("task_id".into(), json!(parent.from_task_id)),
    ]);
    if removed {
        write.record_kind_metadata(
            operation,
            KNOWLEDGE_REMOVED,
            &caller.tenant_id,
            (vec![refs.clone()], metadata.clone()),
        );
    }
    if relayed {
        metadata.insert("recorded_for".into(), json!(caller.person_id()));
    }
    if action == "change" {
        metadata.insert("before".into(), json!({"rule": before_rule}));
        metadata.insert("after".into(), json!({"rule": entry.rule}));
    }
    name_proposer(&mut metadata, caller, (proposer, parent));
    write.record_kind_metadata(
        operation,
        KNOWLEDGE_APPROVED,
        &caller.tenant_id,
        (vec![refs], metadata),
    );
}

#[derive(Clone, Debug)]
pub struct PersonRequestWrite {
    pub request: PersonRequest,
    pub removed: Vec<String>,
}

pub async fn reject_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
    mut rejection: PersonRequestRejection,
) -> Result<PersonRequestWrite, PersonRequestError> {
    let operation = WriteOperation::RejectPersonRequest;
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await??;
    let (locked, relay, _) = Box::pin(decision_person_request(
        write,
        caller,
        space,
        proposal_id,
        DecisionArgs {
            operation,
            duplicate_of: rejection.duplicate_of.as_ref(),
            quote: rejection.quote.take(),
            edit_has_content: false,
            allow_needs_click: false,
        },
    ))
    .await?;
    Box::pin(persist_rejection(write, caller, locked, (rejection, relay))).await
}

async fn persist_rejection(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedProposalChild,
    (rejection, relay): (PersonRequestRejection, Option<RelayContext>),
) -> Result<PersonRequestWrite, PersonRequestError> {
    let operation = WriteOperation::RejectPersonRequest;
    let parent = locked.parent;
    let (model, rejection, mut removed) = prepare_rejection(
        write,
        caller,
        &parent,
        (locked.proposal, locked.entry, locked.duplicate),
        rejection,
    )
    .await?;
    let (proposal_id, proposer) = (model.id, model.requested_by);
    let from_step_up_page = rejection.from_step_up_page;
    let actor = require_stored_id(caller.person_id())?;
    super::knowledge_files::end_proposal_files(write, slice::from_ref(&model), Some(actor))
        .await
        .map_err(KnowledgeError::from)?;
    let decision = save_decision(
        write.transaction(),
        caller,
        model,
        ("rejected", rejection.text),
        (relay.is_some(), from_step_up_page),
    )
    .await?;
    if let Some(relay) = &relay {
        let recorded = (Some(proposal_id), decision.0, RelayAct::Decline, None, None);
        relay
            .record(write, caller, RelayTarget::Request(&parent), recorded)
            .await?;
        removed.extend(relay.removed.iter().cloned());
    }
    let request = finish_decision(
        write,
        caller,
        parent,
        (
            operation,
            decision,
            Some(Decline {
                proposer,
                reason: rejection.reason,
            }),
        ),
        relay.is_some(),
    )
    .await?;
    Ok(PersonRequestWrite { request, removed })
}

async fn prepare_rejection(
    write: &Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    (mut model, entry, duplicate_entry): (proposal::Model, entry::Model, Option<entry::Model>),
    rejection: PersonRequestRejection,
) -> Result<(proposal::Model, PersonRequestRejection, Vec<String>), PersonRequestError> {
    let number = parent
        .number
        .ok_or_else(|| anyhow::anyhow!("Proposal request has no key number"))?;
    check_rejection_hash(write, caller, parent, &model, &rejection.hash).await?;
    let duplicate = validate_duplicate_entry(
        model.space_id,
        rejection.duplicate_of.as_ref(),
        duplicate_entry,
    )?;
    model.decline_duplicate_of = duplicate;
    model.decline_reason = rejection.reason.map(|reason| reason.as_str().into());
    let (rejection, removed) = clean_rejection(
        rejection,
        &format_key(KeyKind::Request, number),
        write.state().settings().core.texts.reason,
    )?;
    if model.action == "create" {
        KnowledgeRepository::builder()
            .connection(write.transaction())
            .build()
            .release_unpublished(&[entry.id], now_millis()?)
            .await?;
    }
    Ok((model, rejection, removed))
}

/// What a decline adds to the events a decision records.
struct Decline {
    proposer: Uuid,
    reason: Option<super::DeclineReason>,
}

/// The event's recipients for news of a proposal: its proposer, unless the act was theirs.
pub(super) fn told(caller: &Caller, proposer: Uuid) -> Value {
    let other = Some(proposer).filter(|id| id.to_string() != caller.person_id());
    json!(other.into_iter().collect::<Vec<_>>())
}

/// Tells the proposer, and names the agent that proposed for them.
fn name_proposer(
    metadata: &mut BTreeMap<String, Value>,
    caller: &Caller,
    (proposer, parent): (Uuid, &person_request::Model),
) {
    // A reversal nobody proposed tells nobody.
    if parent.reverses_decision.is_some() {
        return;
    }
    metadata.insert("recipients".into(), told(caller, proposer));
    if let Some(agent) = parent.requester_agent_id {
        metadata.insert("agent".into(), json!(agent));
    }
}

async fn finish_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: person_request::Model,
    (operation, (decision, decision_at), decline): (
        WriteOperation,
        (Uuid, DateTimeWithTimeZone),
        Option<Decline>,
    ),
    relayed: bool,
) -> Result<PersonRequest, PersonRequestError> {
    let parent_space_id = parent
        .space_id
        .ok_or_else(|| anyhow::anyhow!("Proposal request has no space"))?;
    let resolved = close_if_decided(write.transaction(), parent.clone(), decision).await?;
    let result = Box::pin(person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        Some(&parent_space_id.to_string()),
        ItemRef::Id(&parent.id.to_string()),
    ))
    .await?;
    let mut decided = BTreeMap::from([("decision".into(), json!(decision))]);
    if let Some(decline) = &decline {
        decided.insert("request".into(), json!(parent.id));
        if let Some(reason) = decline.reason {
            decided.insert("reason".into(), json!(reason.as_str()));
        }
    }
    let resolved_relay = relayed
        && decline
            .as_ref()
            .is_some_and(|decline| resolved && decline.proposer.to_string() == caller.person_id());
    if relayed && decline.is_some() && !resolved_relay {
        decided.insert("recorded_for".into(), json!(caller.person_id()));
    }
    if let Some(decline) = decline {
        let declined = (decided.clone(), decline);
        record_decline(write, caller, (operation, &parent), declined, resolved);
    }
    if resolved {
        record_resolved_decision(write, caller, &parent, decided, (operation, resolved_relay));
    }
    if let Some(agent_id) = parent.requester_agent_id {
        write.queue_arrival(
            parent.tenant_id,
            super::request_arrivals::NewArrival::answer(
                (parent.space_id, agent_id),
                (parent.id, parent.from_task_id),
                Some(decision),
                stored_id(caller.person_id()),
                (decision_at, None),
            ),
        );
    }
    Ok(result)
}

pub(super) fn record_resolved_decision(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    decided: BTreeMap<String, Value>,
    (operation, relayed): (WriteOperation, bool),
) {
    let mut metadata = request_event_metadata(parent, REQUEST_RESOLVED, false);
    metadata.extend(decided);
    metadata.remove("recorded_for");
    if relayed {
        metadata.insert("recorded_for".into(), json!(caller.person_id()));
    }
    let mut refs = object_refs("request", parent.id, parent.space_id);
    if let Some(record) = &mut refs.record {
        record.key = parent
            .number
            .map(|number| format_key(KeyKind::Request, number));
    }
    let kind = (vec![refs], metadata);
    write.record_kind_metadata(operation, REQUEST_RESOLVED, &caller.tenant_id, kind);
}

/// The proposer hears of each decline, the one that closes the request too.
fn record_decline(
    write: &mut Write<'_>,
    caller: &Caller,
    (operation, parent): (WriteOperation, &person_request::Model),
    (mut metadata, decline): (BTreeMap<String, Value>, Decline),
    resolved: bool,
) {
    // Closing one's own request says it already.
    if resolved && decline.proposer.to_string() == caller.person_id() {
        return;
    }
    name_proposer(&mut metadata, caller, (decline.proposer, parent));
    let mut refs = object_refs("request", parent.id, parent.space_id);
    if let Some(record) = &mut refs.record {
        record.key = parent
            .number
            .map(|number| format_key(KeyKind::Request, number));
    }
    let kind = (vec![refs], metadata);
    write.record_kind_metadata(operation, KNOWLEDGE_DECLINED, &caller.tenant_id, kind);
}

async fn decision_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
    args: DecisionArgs<'_>,
) -> Result<
    (
        LockedProposalChild,
        Option<super::request_relays::RelayContext>,
        Option<StepUpWait>,
    ),
    PersonRequestError,
> {
    let DecisionArgs {
        operation,
        duplicate_of,
        quote,
        edit_has_content,
        allow_needs_click,
    } = args;
    let space = check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    let observed = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(proposal_id)
        .await?
        .filter(|proposal| proposal.space_id == space.space.id)
        .ok_or(PersonRequestError::NotFound)?;
    let duplicate_id =
        resolve_candidate_duplicate_id(write, caller, space.space.id, duplicate_of).await?;
    let (locked, space) = lock_proposal_rows(
        write,
        caller,
        &space.space.id.to_string(),
        ItemRef::Id(&observed.request_id.to_string()),
        (
            &observed.id.to_string(),
            operation,
            duplicate_id,
            edit_has_content,
        ),
    )
    .await?;
    if caller.is_agent()
        && operation == WriteOperation::ApprovePersonRequest
        && super::knowledge_rules::is_rule_change(&locked.entry, &locked.proposal)
        && super::step_ups::step_up_served(write.state().settings())
    {
        return Err(refuse_rule_relay(write, caller, &space, &locked, quote.is_some()).await);
    }
    let (relay, needs_click) = authorize_decision_relay(
        write,
        caller,
        (&space, &locked),
        (operation, quote, allow_needs_click),
    )
    .await?;
    Ok((locked, relay, needs_click))
}

async fn authorize_decision_relay(
    write: &Write<'_>,
    caller: &Caller,
    (space, locked): (&AuthorizedSpace, &LockedProposalChild),
    (operation, quote, allow_needs_click): (WriteOperation, Option<String>, bool),
) -> Result<(Option<RelayContext>, Option<StepUpWait>), PersonRequestError> {
    let (relay, needs_click) = match decision_relay(write, caller, locked, operation, quote).await {
        Ok(relay) => (relay, None),
        Err(PersonRequestError::NeedsClick(wait)) if allow_needs_click => (None, Some(*wait)),
        Err(error) => return Err(error),
    };
    let decider_role = if relay.is_some() {
        crate::read_role(
            write.transaction(),
            caller.person_id(),
            &space.space.id.to_string(),
        )
        .await?
        .ok_or(SpaceAccessError::PermissionRequired)?
    } else {
        space.role
    };
    check_parent_child_state(
        write,
        caller,
        (space, &locked.parent, &locked.proposal, &locked.entry),
        operation,
        decider_role,
    )
    .await?;
    if operation == WriteOperation::ApprovePersonRequest && relay.is_some() {
        if caller.agent_id().is_some_and(|id| {
            Some(id) == locked.proposal.requester_agent_id
                || Some(id) == locked.parent.requester_agent_id
        }) {
            return Err(kept_from_relay(write, caller, &locked.parent, &locked.entry).await?);
        }
        if locked.proposal.action == "delete" && locked.entry.deleted_at.is_some() {
            return Err(PersonRequestError::ProposalStale);
        }
    }
    Ok((relay, needs_click))
}

async fn refuse_rule_relay(
    write: &Write<'_>,
    caller: &Caller,
    space: &super::space_access::AuthorizedSpace,
    locked: &LockedProposalChild,
    has_quote: bool,
) -> PersonRequestError {
    let sign_in = match super::request_relays::relay_gate(
        write,
        caller,
        RelayTarget::Entry(&locked.parent, &locked.entry),
        (has_quote, RelayAct::Approve),
    )
    .await
    {
        Ok(Some(sign_in)) => sign_in,
        Ok(None) => return CallerError::AgentNotFound.into(),
        Err(error) => return error,
    };
    let decider_role = match crate::read_role(
        write.transaction(),
        caller.person_id(),
        &space.space.id.to_string(),
    )
    .await
    {
        Ok(Some(role)) => role,
        Ok(None) => return SpaceAccessError::PermissionRequired.into(),
        Err(error) => return error.into(),
    };
    if let Err(error) = check_parent_child_state(
        write,
        caller,
        (space, &locked.parent, &locked.proposal, &locked.entry),
        WriteOperation::ApprovePersonRequest,
        decider_role,
    )
    .await
    {
        return error;
    }
    let names = match super::people::people_names(
        write.transaction(),
        &caller.tenant_id,
        slice::from_ref(&caller.person_id),
    )
    .await
    {
        Ok(names) => names,
        Err(error) => return error.into(),
    };
    let person_name = names
        .get(&caller.person_id)
        .map_or("its decider", String::as_str);
    let Some(link) = request_short_link(write.state().settings(), &locked.parent.link_token) else {
        return anyhow::anyhow!("Step-up page served without a request short link").into();
    };
    PersonRequestError::RuleStepUpRelay {
        request_id: locked.parent.id,
        tool_name: sign_in.tool_name,
        detail: agent_only(format!(
            "The change to {} isn't approved yet. It changes a Rule, so {person_name} approves it at {link}.",
            locked.entry.path
        )),
    }
}

pub(super) async fn lock_parent_child(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
    (child, operation, duplicate_id): (&str, WriteOperation, Option<Uuid>),
) -> Result<LockedProposalChild, PersonRequestError> {
    let (locked, space) = lock_proposal_rows(
        write,
        caller,
        space,
        item,
        (child, operation, duplicate_id, false),
    )
    .await?;
    check_parent_child_state(
        write,
        caller,
        (&space, &locked.parent, &locked.proposal, &locked.entry),
        operation,
        space.role,
    )
    .await?;
    Ok(locked)
}

pub(super) async fn lock_proposal_rows(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
    (child, operation, duplicate_id, edit_has_content): (&str, WriteOperation, Option<Uuid>, bool),
) -> Result<(LockedProposalChild, super::space_access::AuthorizedSpace), PersonRequestError> {
    let (space, space_lock) =
        lock_proposal_space(write, caller, space, (child, edit_has_content), operation).await?;
    let (observed, child_observed) = observed_rows(write, space.space.id, item, child).await?;
    let batches = lock_batch_tasks(write, operation, (&observed, &child_observed)).await?;
    let (mut parents, mut entry, mut duplicate) = lock_proposal_parent(
        write,
        space.space.tenant_id,
        (&observed, &child_observed),
        (operation, duplicate_id, batches),
    )
    .await?;
    let mut child = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .locked(observed.id, child)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let needs_content_lock = child.new_content.is_some()
        || edit_has_content
        || held_edit::held_has_content(&child, caller);
    if operation == WriteOperation::ApprovePersonRequest
        && (child.new_rule == Some(true) || (entry.rule && needs_content_lock))
        && !matches!(space_lock, SpaceWriteLock::Exclusive)
    {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    settle_batches(
        write,
        &mut parents,
        (&mut child, &mut entry, duplicate.as_mut()),
    )
    .await?;
    let parent = parents
        .into_iter()
        .find(|parent| parent.id == observed.id)
        .ok_or(PersonRequestError::NotFound)?;
    Ok((
        LockedProposalChild {
            parent,
            proposal: child,
            identity: space.identity(write.handle()).await?,
            entry,
            duplicate,
        },
        space,
    ))
}

async fn lock_proposal_space(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
    (child, edit_has_content): (&str, bool),
    operation: WriteOperation,
) -> Result<(super::space_access::AuthorizedSpace, SpaceWriteLock), PersonRequestError> {
    let tx = write.transaction();
    let observed_child = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .by_id(child)
        .await?;
    if matches!(
        operation,
        WriteOperation::ApprovePersonRequest | WriteOperation::NotMeKnowledge
    ) && observed_child.as_ref().is_some_and(|proposal| {
        (operation == WriteOperation::ApprovePersonRequest && proposal.action == "delete")
            || (operation == WriteOperation::NotMeKnowledge
                && matches!(proposal.action.as_str(), "create" | "change"))
    }) {
        lock_delete_proposal_pins(tx, caller, space).await?;
    }
    let space_lock = if operation == WriteOperation::ApprovePersonRequest
        && proposal_needs_rules_lock(tx, observed_child.as_ref(), caller, edit_has_content).await?
    {
        SpaceWriteLock::Exclusive
    } else {
        SpaceWriteLock::Share
    };
    let space = lock_request_space_with_lock(write, caller, space, WRITE_ROLES, space_lock).await?;
    Ok((space, space_lock))
}

async fn proposal_needs_rules_lock(
    tx: &DatabaseTransaction,
    proposal: Option<&proposal::Model>,
    caller: &Caller,
    edit_has_content: bool,
) -> Result<bool, PersonRequestError> {
    let Some(proposal) = proposal else {
        return Ok(false);
    };
    if proposal.new_rule == Some(true) {
        return Ok(true);
    }
    let has_content = proposal.new_content.is_some()
        || edit_has_content
        || held_edit::held_has_content(proposal, caller);
    if !has_content {
        return Ok(false);
    }
    Ok(KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&[proposal.knowledge_id])
        .await?
        .iter()
        .any(|entry| entry.rule))
}

/// The batch and its proposal, read before any lock names what to lock.
pub(super) async fn observed_rows(
    write: &Write<'_>,
    space: Uuid,
    item: ItemRef<'_>,
    child: &str,
) -> Result<(person_request::Model, proposal::Model), PersonRequestError> {
    let parent = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .read(&space.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let child = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(child)
        .await?
        .filter(|child| child.request_id == parent.id)
        .ok_or(PersonRequestError::NotFound)?;
    Ok((parent, child))
}

/// Locks the task of every batch this write may settle, before any entry, and names the other
/// batches on the entry that a delete or a taken-back approval sweeps.
pub(super) async fn lock_batch_tasks(
    write: &Write<'_>,
    operation: WriteOperation,
    (observed, child): (&person_request::Model, &proposal::Model),
) -> Result<Vec<Uuid>, PersonRequestError> {
    let tasks = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    if !sweeps_entry(operation, child) {
        if let Some(task) = observed.from_task_id {
            tasks.lock_by_id(&task.to_string()).await?;
        }
        return Ok(Vec::new());
    }
    let batches = entry_batches(write, child.knowledge_id).await?;
    let mut task_ids: BTreeSet<_> = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&batches)
        .await?
        .into_iter()
        .filter_map(|batch| batch.from_task_id)
        .collect();
    task_ids.extend(observed.from_task_id);
    tasks
        .lock_ids(&task_ids.into_iter().collect::<Vec<_>>())
        .await?;
    Ok(batches)
}

/// Whether the write sweeps the entry's other batches: a delete, a promote-to-Rule, or a taken-back approval.
fn sweeps_entry(operation: WriteOperation, child: &proposal::Model) -> bool {
    operation == WriteOperation::NotMeKnowledge
        || (operation == WriteOperation::ApprovePersonRequest
            && (child.action == "delete" || child.new_rule == Some(true)))
}

/// The batches a sweep of the entry may settle: with an open proposal on it, or a held Not me.
pub(super) async fn entry_batches(
    write: &Write<'_>,
    entry: Uuid,
) -> Result<Vec<Uuid>, PersonRequestError> {
    entries_batches(write, &BTreeSet::from([entry])).await
}

/// The batches a sweep of these entries may settle: with an open proposal on them, or a held Not me.
pub(super) async fn entries_batches(
    write: &Write<'_>,
    entries: &BTreeSet<Uuid>,
) -> Result<Vec<Uuid>, PersonRequestError> {
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let mut batches = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .pending_parent_ids_for_entries(entries)
        .await?;
    batches.extend(
        RequestHoldRepository::builder()
            .connection(write.transaction())
            .build()
            .held_void_parent_ids_for_entries(entries, None)
            .await?,
    );
    Ok(batches)
}

/// Settles the batches' due Not me, then reads again what a settle writes: the proposal and, for a
/// declined create, its entry.
async fn settle_batches(
    write: &mut Write<'_>,
    batches: &mut [person_request::Model],
    (child, entry, duplicate): (
        &mut proposal::Model,
        &mut entry::Model,
        Option<&mut entry::Model>,
    ),
) -> Result<(), PersonRequestError> {
    if !settle_held_voids(write, batches, |_, _| HoldAction::Keep).await? {
        return Ok(());
    }
    *child = reload_proposal(write, child.id).await?;
    *entry = reload_entry(write, entry.id).await?;
    if let Some(row) = duplicate {
        *row = reload_entry(write, row.id).await?;
    }
    Ok(())
}

pub(super) async fn reload_proposal(
    write: &Write<'_>,
    id: Uuid,
) -> Result<proposal::Model, PersonRequestError> {
    KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&id.to_string())
        .await?
        .ok_or(PersonRequestError::NotFound)
}

pub(super) async fn reload_entry(
    write: &Write<'_>,
    id: Uuid,
) -> Result<entry::Model, PersonRequestError> {
    KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&[id])
        .await?
        .pop()
        .ok_or(PersonRequestError::NotFound)
}

pub(super) async fn lock_delete_proposal_pins(
    tx: &DatabaseTransaction,
    caller: &Caller,
    space: &str,
) -> Result<(), SpaceAccessError> {
    lock_tenant_for_write(tx, &caller.tenant_id).await?;
    let (space, _) = tenant_space(tx, caller, space).await?;
    PinLockRepository(tx).lock(space.tenant_id, space.id).await
}

async fn check_parent_child_state(
    write: &Write<'_>,
    caller: &Caller,
    (space, parent, child, entry): (
        &super::space_access::AuthorizedSpace,
        &person_request::Model,
        &proposal::Model,
        &entry::Model,
    ),
    operation: WriteOperation,
    decider_role: SpaceRole,
) -> Result<(), PersonRequestError> {
    if matches!(
        operation,
        WriteOperation::ApprovePersonRequest
            | WriteOperation::RejectPersonRequest
            | WriteOperation::DismissKnowledge
            | WriteOperation::ViewKnowledge
    ) && super::knowledge_rules::is_rule_change(entry, child)
        && decider_role == SpaceRole::Contributor
    {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    if matches!(
        operation,
        WriteOperation::ApprovePersonRequest | WriteOperation::ViewKnowledge
    ) && parent.reverses_decision.is_none()
        && decider_role == SpaceRole::Contributor
        && Some(child.requested_by) == stored_id(&caller.person_id)
    {
        return Err(PersonRequestError::OwnParty {
            agent_proposed: child.requester_agent_id.is_some(),
        });
    }
    crate::open_space(write, space.space.id, crate::SpaceEntry::Target(space.role)).await?;
    if child.status == "stale" {
        return Err(PersonRequestError::ProposalStale);
    }
    if parent.status == "withdrawn" || child.status == "withdrawn" {
        let at = if parent.status == "withdrawn" {
            parent.decided_at
        } else {
            child.decided_at
        };
        return Err(
            super::person_request_withdraw::withdrawn_error(write, caller, parent, at).await?,
        );
    }
    if parent.status != "pending" || child.status != "pending" {
        return Err(proposal_decided_error(write, child, operation).await?);
    }
    if operation == WriteOperation::ViewKnowledge && proposal_outdated(child, entry) {
        return Err(PersonRequestError::Outdated {
            written_for: child.base_version,
        });
    }
    if operation == WriteOperation::RejectPersonRequest && parent.reverses_decision.is_some() {
        let number = parent.number.ok_or(PersonRequestError::NotFound)?;
        return Err(super::request_ask::invalid(
            "proposal",
            message!(
                messages,
                "core-validation-failed-reversing-proposal",
                request = MessageValue::Text(format_key(KeyKind::Request, number))
            ),
        ));
    }
    Ok(())
}

async fn proposal_decided_error(
    write: &Write<'_>,
    child: &proposal::Model,
    operation: WriteOperation,
) -> Result<PersonRequestError, PersonRequestError> {
    if operation == WriteOperation::RevisePersonRequest
        || !matches!(child.status.as_str(), "approved" | "rejected" | "dismissed")
    {
        return Ok(PersonRequestError::Decided);
    }
    Ok(PersonRequestError::AlreadyDecided(message!(
        messages,
        "request-already-decided-proposal",
        decision = MessageValue::Text(child.status.clone()),
        decider = decision_name(write, child.decided_by).await?
    )))
}

async fn save_decision(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    model: proposal::Model,
    (status, reason): (&str, Option<String>),
    channel_source: (bool, bool),
) -> Result<(Uuid, DateTimeWithTimeZone), PersonRequestError> {
    let (channel, device, tool) =
        resolution_channel_and_tool(transaction, caller, model.request_id, channel_source).await?;
    let decision = Uuid::now_v7();
    let decided_at = stored_time(now_millis()?)?;
    let (reason_code, duplicate) = (model.decline_reason.clone(), model.decline_duplicate_of);
    let mut model = model.into_active_model();
    model.decline_reason = Set(reason_code);
    model.decline_duplicate_of = Set(duplicate);
    model.decision_id = Set(Some(decision));
    model.status = Set(status.to_owned());
    model.decided_by = Set(Some(require_stored_id(&caller.person_id)?));
    model.decided_at = Set(Some(decided_at));
    model.decided_channel = Set(Some(channel.into()));
    model.decided_device = Set(device);
    model.decided_tool = Set(tool);
    model.reject_reason = Set(reason);
    model.held_edit = Set(None);
    model.held_edit_by = Set(None);
    KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    Ok((decision, decided_at))
}

pub(super) async fn close_if_decided(
    transaction: &DatabaseTransaction,
    parent: person_request::Model,
    decision: Uuid,
) -> Result<bool, PersonRequestError> {
    let children = KnowledgeProposalRepository::builder()
        .connection(transaction)
        .build()
        .children(&[parent.id])
        .await?;
    if children.iter().any(|(child, _)| child.status == "pending") {
        return Ok(false);
    }
    let (child, _) = children
        .iter()
        .find(|(child, _)| child.decision_id == Some(decision))
        .ok_or_else(|| anyhow::anyhow!("Closing proposal decision is missing"))?;
    let mut model = parent.into_active_model();
    model.status = Set("resolved".to_owned());
    model.open_task_id = Set(None);
    model.decided_by = Set(child.decided_by);
    model.decided_at = Set(Some(stored_time(now_millis()?)?));
    model.decision_id = Set(Some(decision));
    keep_channel(&mut model, Some(child));
    PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    Ok(true)
}

pub(super) fn keep_channel(
    model: &mut person_request::ActiveModel,
    decision: Option<&proposal::Model>,
) {
    model.decided_channel = Set(decision.and_then(|child| child.decided_channel.clone()));
    model.decided_device = Set(decision.and_then(|child| child.decided_device.clone()));
    model.decided_tool = Set(decision.and_then(|child| child.decided_tool.clone()));
}
pub(super) async fn resolution_channel_and_tool(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    request_id: Uuid,
    (relayed, from_step_up_page): (bool, bool),
) -> Result<(&'static str, Option<String>, Option<String>), PersonRequestError> {
    if relayed {
        return Ok(("relay", None, None));
    }
    if from_step_up_page && caller.channel == Some(ActorChannel::Web) {
        let person_id = require_stored_id(caller.person_id())?;
        if let Some(opener) =
            super::step_ups::fresh_opener_in(transaction, request_id, person_id).await?
        {
            return Ok(("step_up", None, opener.tool_name));
        }
    }
    let (channel, device) = super::request_decide::decided_channel_and_device(caller);
    Ok((channel, device, None))
}

pub(super) async fn apply_person_request(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person_request: &proposal::Model,
    entry: entry::Model,
    (before, rules_limit): (&EntrySnapshot, u64),
) -> Result<entry::Model, PersonRequestError> {
    if person_request.action == "create" {
        return apply_create(transaction, caller, person_request)
            .boxed()
            .await;
    }
    if person_request.action == "delete" {
        return apply_delete(
            transaction,
            caller,
            entry,
            &person_request.request_id.to_string(),
        )
        .boxed()
        .await;
    }
    if person_request.action != "change" {
        return Err(anyhow::anyhow!("Invalid request action").into());
    }
    if let Some(name) = &person_request.new_path {
        ensure_path_available(
            transaction,
            &person_request.space_id.to_string(),
            name,
            Some(&entry.id.to_string()),
        )
        .await?;
    }
    let changes = proposed_knowledge_changes(person_request, before)?;
    Ok(apply_changes(
        transaction,
        caller,
        entry,
        changes,
        (
            Some(&person_request.request_id.to_string()),
            None,
            before.content.as_deref(),
            rules_limit,
        ),
    )
    .boxed()
    .await?)
}

fn proposed_knowledge_changes(
    person_request: &proposal::Model,
    before: &EntrySnapshot,
) -> Result<KnowledgeChanges, PersonRequestError> {
    let (summary, body) =
        if person_request.new_summary.is_none() && person_request.new_content.is_none() {
            (before.summary.clone(), before.content.clone())
        } else {
            (
                person_request.new_summary.clone(),
                person_request.new_content.clone(),
            )
        };
    let display_name = if person_request.clear_display_name {
        super::DisplayNameChange::Clear
    } else {
        person_request.new_display_name.clone().map_or(
            super::DisplayNameChange::Keep,
            super::DisplayNameChange::Set,
        )
    };
    let mut changes =
        KnowledgeChanges::new(None, display_name, summary, body, person_request.new_rule)?;
    // Checked when it was proposed; a reversal's is the entry's own earlier path.
    changes.path = person_request.new_path.clone();
    Ok(changes)
}

async fn apply_create(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    proposal: &proposal::Model,
) -> Result<entry::Model, PersonRequestError> {
    let repository = KnowledgeRepository::builder()
        .connection(transaction)
        .build();
    let (entry, number) = lock_create_slot(transaction, &repository, proposal).await?;
    let summary = proposal
        .new_summary
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Create proposal has no summary"))?;
    let content = proposal
        .new_content
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Create proposal has no content"))?;
    let display_name = (!proposal.clear_display_name)
        .then(|| proposal.new_display_name.clone())
        .flatten();
    let derived = stored_derived_display_name(&entry.path, display_name.as_deref(), Some(&content));
    let mut entry = entry.into_active_model();
    entry.display_name = Set(display_name);
    entry.derived_display_name = Set(derived);
    entry.latest_version = Set(Some(number));
    entry.deleted_at = Set(None);
    entry.updated_at = Set(stored_time(now_millis()?)?);
    let entry = repository.update(entry).await?;
    append_version(
        transaction,
        caller,
        &entry,
        Some((summary, content)),
        (Some(&proposal.request_id.to_string()), None),
    )
    .await?;
    Ok(entry)
}

async fn lock_create_slot(
    transaction: &DatabaseTransaction,
    repository: &KnowledgeRepository<'_, DatabaseTransaction>,
    proposal: &proposal::Model,
) -> Result<(entry::Model, i64), PersonRequestError> {
    let entry = repository
        .lock_by_id(&proposal.knowledge_id.to_string())
        .await?
        .filter(|entry| {
            (entry.latest_version.is_none() || entry.deleted_at.is_some())
                && entry.path_key.is_some()
        })
        .ok_or(PersonRequestError::Outdated {
            written_for: proposal.base_version,
        })?;
    ensure_path_available(
        transaction,
        &proposal.space_id.to_string(),
        &entry.path,
        Some(&entry.id.to_string()),
    )
    .await?;
    if let Some(number) = entry.latest_version {
        let version = crate::repository::KnowledgeVersionRepository::builder()
            .connection(transaction)
            .build()
            .by_number(&entry.id.to_string(), number)
            .await?;
        if version.kind != "deletion" {
            return Err(PersonRequestError::Outdated {
                written_for: proposal.base_version,
            });
        }
    }
    let number = next_version(transaction, entry.id).await?;
    Ok((entry, number))
}

async fn read_proposal_for_hash(
    write: &Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    model: &proposal::Model,
    held_edits: held_edit::HeldEdits,
) -> Result<(super::KnowledgeProposal, Vec<String>), PersonRequestError> {
    let parent_space_id = parent
        .space_id
        .ok_or_else(|| anyhow::anyhow!("Proposal request has no space"))?;
    let current = person_request_result_mode(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        (
            Some(&parent_space_id.to_string()),
            ItemRef::Id(&parent.id.to_string()),
        ),
        held_edits,
    )
    .await?;
    let difference = proposal_difference_for(&current.details, &model.id.to_string());
    let proposal = current
        .details
        .proposals
        .into_iter()
        .find(|child| child.id == model.id.to_string())
        .ok_or(PersonRequestError::NotFound)?;
    Ok((proposal, difference))
}

async fn check_hash(
    write: &Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    model: &proposal::Model,
    hash: &str,
) -> Result<(), PersonRequestError> {
    validate_proposal_hash(hash)?;
    let (proposal, difference) =
        read_proposal_for_hash(write, caller, parent, model, held_edit::HeldEdits::Shown).await?;
    if proposal.hash != hash {
        return Err(PersonRequestError::ProposalChanged {
            proposal: Box::new(proposal),
            difference,
        });
    }
    Ok(())
}

async fn check_rejection_hash(
    write: &Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    model: &proposal::Model,
    hash: &str,
) -> Result<(), PersonRequestError> {
    match check_hash(write, caller, parent, model, hash).await {
        Err(shown_err @ PersonRequestError::ProposalChanged { .. })
            if !caller.is_agent()
                && model.held_edit_by.is_some()
                && model.held_edit_by == stored_id(&caller.person_id) =>
        {
            let (hidden, _) =
                read_proposal_for_hash(write, caller, parent, model, held_edit::HeldEdits::Hidden)
                    .await?;
            if hidden.hash == hash {
                Ok(())
            } else {
                Err(shown_err)
            }
        }
        other => other,
    }
}

async fn apply_delete(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    entry: entry::Model,
    person_request: &str,
) -> Result<entry::Model, PersonRequestError> {
    if entry.deleted_at.is_some() {
        return Err(PersonRequestError::ProposalStale);
    }
    let entry =
        super::knowledge::append_removal(transaction, caller, entry, (Some(person_request), None))
            .await?;
    remove_entry_pins(transaction, &entry).await?;
    Ok(entry)
}

enum BoundProposalApply {
    Applied {
        proposal: Box<proposal::Model>,
        entry: Box<AppliedEntry>,
        spent_step_up: bool,
    },
    Waiting(Box<StepUpWait>),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct AppliedEntry {
    pub(super) entry: entry::Model,
    pub(super) before_rule: bool,
    pub(super) published_attachment: bool,
}

pub(super) async fn waiting_person_name(
    transaction: &DatabaseTransaction,
    tenant: &str,
    parent: &person_request::Model,
    caller: &Caller,
) -> Result<String, PersonRequestError> {
    let assigned = parent.waits_on.map(|id| id.to_string());
    let ids = match &assigned {
        Some(id) if id != &caller.person_id => vec![id.clone(), caller.person_id.clone()],
        _ => vec![caller.person_id.clone()],
    };
    let mut names = super::people::people_names(transaction, tenant, &ids).await?;
    assigned
        .and_then(|id| names.remove(&id))
        .or_else(|| names.remove(&caller.person_id))
        .ok_or_else(|| anyhow::anyhow!("Waiting person name is missing").into())
}

pub(super) async fn prepare_bound_target(
    write: &Write<'_>,
    caller: &Caller,
    (parent, stored, entry): (&person_request::Model, &proposal::Model, &entry::Model),
    (hash, edit): (&str, Option<&KnowledgeChanges>),
) -> Result<(proposal::Model, bool, String, proposal::Model), PersonRequestError> {
    if stored.action != "create" && !entry_matches_base(entry, stored) {
        return Err(PersonRequestError::Outdated {
            written_for: stored.base_version,
        });
    }
    if edit.is_some() && stored.action == "change" && entry.deleted_at.is_some() {
        return Err(PersonRequestError::Validation {
            field: "edit",
            detail: message!(
                messages,
                "core-validation-failed-edit-restores-deleted-entry"
            ),
        });
    }
    let base = if stored.action == "create" {
        None
    } else {
        // Match proposal reads by hashing the last content version at or before the base.
        Some(
            KnowledgeVersionRepository::builder()
                .connection(write.transaction())
                .build()
                .last_content(&entry.id.to_string())
                .await?,
        )
    };
    let base_row = match_proposal_hash(
        write,
        caller,
        (parent, stored, entry),
        base.as_ref(),
        (hash, edit.is_some()),
    )
    .await?;
    let mut target = match edit {
        Some(changes) => held_edit::lay_over(base_row.clone(), changes),
        None => base_row.clone(),
    };
    if !removes_only_published_files(&target, base.as_ref().and_then(|row| row.file_ids.as_ref()))?
    {
        return Err(PersonRequestError::Outdated {
            written_for: stored.base_version,
        });
    }
    let changed = !held_edit::effective_fields_equal(&target, stored, base.as_ref());
    target.edited = changed;
    let target_hash = proposal_hash(&target, entry, base.as_ref())?;
    Ok((target, changed, target_hash, base_row))
}

async fn apply_bound_proposal(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, stored, needs_click): (&person_request::Model, proposal::Model, Option<StepUpWait>),
    entry: entry::Model,
    (hash, edit, edit_removed): (&str, Option<&KnowledgeChanges>, Vec<String>),
) -> Result<BoundProposalApply, PersonRequestError> {
    let (target, changed, target_hash, reviewed) =
        prepare_bound_target(write, caller, (parent, &stored, &entry), (hash, edit)).await?;
    if let Some(click_wait) = needs_click {
        let wait = hold_after_click(
            write,
            caller,
            (&stored, &target, &entry, &reviewed),
            (click_wait, changed, edit_removed),
        )
        .await?;
        return Ok(BoundProposalApply::Waiting(Box::new(wait)));
    }
    let mut spent_step_up = false;
    if is_rule_change(&entry, &stored) {
        if let Some(wait) = wait_for_rule_step_up(
            write,
            caller,
            (parent, &stored, &target, &entry, &reviewed),
            (&target_hash, edit.is_some(), changed, edit_removed),
        )
        .await?
        {
            return Ok(BoundProposalApply::Waiting(Box::new(wait)));
        }
        spent_step_up = true;
    }
    let (target, entry) = if changed {
        commit_edited_target(write, caller, (&stored, target, &reviewed), entry).await?
    } else {
        (stored, entry)
    };
    let entry = Box::pin(apply_target_and_effects(
        write,
        caller,
        (parent, &target),
        entry,
    ))
    .await?;
    Ok(BoundProposalApply::Applied {
        proposal: Box::new(target),
        entry: Box::new(entry),
        spent_step_up,
    })
}

async fn hold_after_click(
    write: &mut Write<'_>,
    caller: &Caller,
    (stored, target, entry, reviewed): (
        &proposal::Model,
        &proposal::Model,
        &entry::Model,
        &proposal::Model,
    ),
    (mut wait, changed, edit_removed): (StepUpWait, bool, Vec<String>),
) -> Result<StepUpWait, PersonRequestError> {
    if !is_rule_change(entry, stored) {
        return Err(PersonRequestError::NeedsClick(Box::new(wait)));
    }
    if !super::step_ups::step_up_served(write.state().settings()) {
        return Err(PersonRequestError::NoApprovalPage(message!(
            messages,
            "core-server-feature-unsupported-rule-step-up"
        )));
    }
    if wait.destination.is_none() {
        return Err(PersonRequestError::NoApprovalPage(wait.detail));
    }
    hold_or_clear_edit(write, caller, (stored, target, entry, reviewed), changed).await?;
    wait.proposal_id = Some(stored.id.to_string());
    wait.removed = edit_removed;
    write.finish_without_record();
    Ok(wait)
}

pub(super) struct EntryFileEffects {
    pub(super) published: bool,
    removed: RemovedEntryFiles,
}

impl EntryFileEffects {
    pub(super) fn record(self, write: &mut Write<'_>, tenant_id: &str) {
        self.removed.record(write, tenant_id);
        if self.published {
            // The approval can still refuse; a refusal recorded on a key commits unmarked writes.
            write.mark_mutated();
        }
    }
}

pub(super) async fn apply_entry_files_in(
    tx: &DatabaseTransaction,
    write: &Write<'_>,
    caller: &Caller,
    target: &proposal::Model,
    entry: &entry::Model,
) -> Result<EntryFileEffects, PersonRequestError> {
    let removed = super::knowledge_files::file_ids(target.removed_file_ids.as_ref())?;
    let attached = super::knowledge_files::file_ids(target.attached_file_ids.as_ref())?;
    let removed = super::knowledge_files::remove_entry_files_in(tx, write, caller, entry, &removed)
        .await
        .map_err(KnowledgeError::from)?;
    let published = super::knowledge_files::publish_entry_files_in(tx, entry, &attached)
        .await
        .map_err(KnowledgeError::from)?;
    Ok(EntryFileEffects { published, removed })
}

async fn apply_entry_files(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &proposal::Model,
    entry: &entry::Model,
) -> Result<bool, PersonRequestError> {
    let effects = apply_entry_files_in(write.transaction(), write, caller, target, entry).await?;
    let published = effects.published;
    effects.record(write, &caller.tenant_id);
    Ok(published)
}

async fn apply_target_and_effects(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, target): (&person_request::Model, &proposal::Model),
    entry: entry::Model,
) -> Result<AppliedEntry, PersonRequestError> {
    let before_rule = entry.rule;
    let before = EntrySnapshot::read(write.transaction(), &entry).await?;
    let published = apply_entry_files(write, caller, target, &entry).await?;
    let rules_limit = write.state().settings().core.texts.rules as u64;
    let entry = apply_person_request(
        write.transaction(),
        caller,
        target,
        entry,
        (&before, rules_limit),
    )
    .boxed()
    .await?;
    finish_applied_side_effects(
        write,
        caller,
        (parent, target),
        (&entry, &before),
        before_rule,
    )
    .boxed()
    .await?;
    Ok(AppliedEntry::builder()
        .entry(entry)
        .before_rule(before_rule)
        .published_attachment(published)
        .build())
}

fn entry_matches_base(entry: &entry::Model, stored: &proposal::Model) -> bool {
    entry.latest_version == stored.base_version
        && Some(&entry.path) == stored.base_path.as_ref()
        && entry.display_name == stored.base_display_name
}

async fn wait_for_rule_step_up(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, stored, target, entry, reviewed): (
        &person_request::Model,
        &proposal::Model,
        &proposal::Model,
        &entry::Model,
        &proposal::Model,
    ),
    (target_hash, has_edit, changed, edit_removed): (&str, bool, bool, Vec<String>),
) -> Result<Option<StepUpWait>, PersonRequestError> {
    let Some(mut wait) = try_spend_rule_step_up(write, caller, parent, stored, target_hash).await?
    else {
        return Ok(None);
    };
    if has_edit && wait.destination.is_none() {
        return Err(PersonRequestError::NoApprovalPage(wait.detail));
    }
    wait.proposal_id = Some(stored.id.to_string());
    wait.removed = edit_removed;
    if has_edit {
        hold_or_clear_edit(write, caller, (stored, target, entry, reviewed), changed).await?;
    }
    Ok(Some(wait))
}

async fn commit_edited_target(
    write: &mut Write<'_>,
    caller: &Caller,
    (stored, target, reviewed): (&proposal::Model, proposal::Model, &proposal::Model),
    entry: entry::Model,
) -> Result<(proposal::Model, entry::Model), PersonRequestError> {
    let target = save_edited_target(write, caller, (stored, target, reviewed), &entry).await?;
    if target.action != "create" {
        return Ok((target, entry));
    }
    refresh_reserved_entry(write, &target, &entry).await?;
    let reloaded = KnowledgeRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&[entry.id])
        .await?
        .into_iter()
        .next()
        .ok_or(PersonRequestError::NotFound)?;
    Ok((target, reloaded))
}

async fn match_proposal_hash(
    write: &Write<'_>,
    caller: &Caller,
    (parent, stored, entry): (&person_request::Model, &proposal::Model, &entry::Model),
    base: Option<&version::Model>,
    (hash, has_edit): (&str, bool),
) -> Result<proposal::Model, PersonRequestError> {
    let seen = held_edit::seen(stored, Some(caller), Some(entry));
    let seen_hash = proposal_hash(&seen, entry, base)?;
    if hash == seen_hash {
        return Ok(seen.into_owned());
    }
    if has_edit && hash == proposal_hash(stored, entry, base)? {
        return Ok(stored.clone());
    }
    check_hash(write, caller, parent, stored, hash).await?;
    Ok(seen.into_owned())
}

async fn check_edit_limits(
    write: &Write<'_>,
    (reviewed, target): (&proposal::Model, &proposal::Model),
    entry: &entry::Model,
) -> Result<(), PersonRequestError> {
    let tx = write.transaction();
    let texts = &write.state().settings().core.texts;
    let before = proposal_snapshot(tx, reviewed, entry).await?;
    let changes = KnowledgeChanges {
        path: target.new_path.clone(),
        display_name: if target.clear_display_name {
            DisplayNameChange::Clear
        } else {
            target
                .new_display_name
                .clone()
                .map_or(DisplayNameChange::Keep, DisplayNameChange::Set)
        },
        summary: target.new_summary.clone(),
        content: target.new_content.clone(),
        rule: None,
        files: Default::default(),
    };
    check_changes_length(&changes, Some(&before), texts)?;
    if target.action == "change" {
        check_proposal_rules_limit(
            tx,
            entry,
            target.new_rule,
            target.new_content.as_deref(),
            texts.rules as u64,
        )
        .await?;
    }
    if let Some(next_path) = target.new_path.as_deref() {
        ensure_path_available(
            tx,
            &target.space_id.to_string(),
            next_path,
            Some(&entry.id.to_string()),
        )
        .await?;
    }
    Ok(())
}

async fn hold_or_clear_edit(
    write: &Write<'_>,
    caller: &Caller,
    (stored, target, entry, reviewed): (
        &proposal::Model,
        &proposal::Model,
        &entry::Model,
        &proposal::Model,
    ),
    changed: bool,
) -> Result<(), PersonRequestError> {
    let caller_id = require_stored_id(&caller.person_id)?;
    let repo = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    if changed {
        check_edit_limits(write, (reviewed, target), entry).await?;
        let mut model = stored.clone().into_active_model();
        model.held_edit = Set(Some(held_edit::encode(target)?));
        model.held_edit_by = Set(Some(caller_id));
        repo.update(model).await?;
    } else if held_edit::is_held_by(stored, caller_id) {
        let mut model = stored.clone().into_active_model();
        model.held_edit = Set(None);
        model.held_edit_by = Set(None);
        repo.update(model).await?;
    }
    Ok(())
}

async fn save_edited_target(
    write: &mut Write<'_>,
    caller: &Caller,
    (stored, mut target, reviewed): (&proposal::Model, proposal::Model, &proposal::Model),
    entry: &entry::Model,
) -> Result<proposal::Model, PersonRequestError> {
    check_edit_limits(write, (reviewed, &target), entry).await?;
    write.mark_mutated();
    KnowledgeProposalRevisionRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![revision_of(stored)])
        .await?;
    target.revision = stored
        .revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Proposal revision exhausted"))?;
    target.revised_by = Some(require_stored_id(&caller.person_id)?);
    target.reviser_agent_id = None;
    target.revised_at = Some(stored_time(now_millis()?)?);
    target.edited = true;
    target.held_edit = None;
    target.held_edit_by = None;
    Ok(KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .update(target.into_active_model().reset_all())
        .await?)
}

pub(super) async fn finish_applied_side_effects(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, model): (&person_request::Model, &proposal::Model),
    (entry, before): (&entry::Model, &EntrySnapshot),
    before_rule: bool,
) -> Result<(), PersonRequestError> {
    if !before_rule && entry.rule {
        super::knowledge_rules::pass_pending_rule_parents(
            write,
            &caller.tenant_id,
            entry,
            Some(parent.id),
        )
        .await?;
    }
    if model.action == "delete" {
        stale_open_proposals(
            write,
            caller,
            WriteOperation::ApprovePersonRequest,
            (entry, super::knowledge_rebase::ProposalEnd::Stale),
            Some((model.id, parent.id)),
        )
        .boxed()
        .await?;
    } else {
        rebase_open_proposals(
            write,
            caller,
            WriteOperation::ApprovePersonRequest,
            (entry, before),
            Some(model.id),
        )
        .boxed()
        .await?;
    }
    Ok(())
}

async fn try_spend_rule_step_up(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    model: &proposal::Model,
    hash: &str,
) -> Result<Option<StepUpWait>, PersonRequestError> {
    let served = super::step_ups::step_up_served(write.state().settings());
    if served
        && super::step_ups::spend_step_up(
            write.transaction(),
            caller,
            super::step_ups::StepUpFor {
                request: Some(parent.id),
                goal: None,
                target: super::step_ups::StepUpTarget::Proposal {
                    proposal: model.id,
                    hash,
                },
            },
        )
        .await?
    {
        write.mark_mutated();
        return Ok(None);
    }
    let waiting_on =
        waiting_person_name(write.transaction(), &caller.tenant_id, parent, caller).await?;
    let short_link = request_short_link(write.state().settings(), &parent.link_token);
    let (detail, destination) = if served {
        let key = format_key(
            KeyKind::Request,
            parent.number.ok_or(PersonRequestError::NotFound)?,
        );
        let link = short_link
            .clone()
            .ok_or_else(|| anyhow::anyhow!("Step-up page served without a request short link"))?;
        (
            message!(
                messages,
                "request-approval-rule-step-up",
                request = MessageValue::Text(key),
                link = MessageValue::Text(link.clone())
            ),
            Some(link),
        )
    } else {
        (
            message!(messages, "core-server-feature-unsupported-rule-step-up"),
            None,
        )
    };
    write.finish_without_record();
    Ok(Some(StepUpWait {
        review: None,
        waiting_on,
        request_id: Some(parent.id.to_string()),
        proposal_id: None,
        short_link,
        detail,
        destination,
        removed: Vec::new(),
        step_up_page: false,
    }))
}

async fn resolve_candidate_duplicate_id(
    write: &Write<'_>,
    caller: &Caller,
    space: Uuid,
    target: Option<&super::KnowledgeTarget>,
) -> Result<Option<Uuid>, PersonRequestError> {
    let Some(target) = target else {
        return Ok(None);
    };
    let tx = write.transaction();
    let found = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .target(&space.to_string(), target, false)
        .await?;
    // Waiting for the row lock of an entry the caller can't read would show that it exists.
    let readable =
        readable_entries(write.state(), tx, Some(caller), found.into_iter().collect()).await?;
    Ok(readable.first().map(|entry| entry.id))
}

fn validate_duplicate_entry(
    space: Uuid,
    requested: Option<&super::KnowledgeTarget>,
    locked: Option<entry::Model>,
) -> Result<Option<Uuid>, PersonRequestError> {
    if requested.is_none() {
        return Ok(None);
    }
    Ok(Some(
        locked
            .filter(|entry| {
                entry.space_id == space
                    && entry.latest_version.is_some()
                    && entry.deleted_at.is_none()
            })
            .ok_or(PersonRequestError::InvalidDuplicateOf)?
            .id,
    ))
}

async fn lock_knowledge_entries(
    transaction: &DatabaseTransaction,
    tenant_id: Uuid,
    entry_id: Uuid,
    duplicate_id: Option<Uuid>,
    settled: &BTreeSet<Uuid>,
) -> Result<(entry::Model, Option<entry::Model>), PersonRequestError> {
    let knowledge = KnowledgeRepository::builder()
        .connection(transaction)
        .build();
    let mut ids = settled.clone();
    ids.insert(entry_id);
    ids.extend(duplicate_id);
    let mut locked = BTreeMap::new();
    // One row at a time in ascending UUID order, so that writes cannot deadlock; a duplicate that
    // no settle writes takes the weaker lock.
    for id in ids {
        let row = if Some(id) == duplicate_id && id != entry_id && !settled.contains(&id) {
            knowledge.lock_key_share_by_id(tenant_id, id).await?
        } else {
            knowledge.lock_by_id(&id.to_string()).await?
        };
        locked.insert(id, row);
    }
    let entry = locked
        .get(&entry_id)
        .cloned()
        .flatten()
        .ok_or(PersonRequestError::NotFound)?;
    let duplicate = duplicate_id.and_then(|id| locked.remove(&id).flatten());
    Ok((entry, duplicate))
}

/// Locks the entries, then the observed batch and the entry's other `batches`.
pub(super) async fn lock_proposal_parent(
    write: &Write<'_>,
    tenant_id: Uuid,
    (observed, child_observed): (&person_request::Model, &proposal::Model),
    (operation, duplicate_id, mut batches): (WriteOperation, Option<Uuid>, Vec<Uuid>),
) -> Result<
    (
        Vec<person_request::Model>,
        entry::Model,
        Option<entry::Model>,
    ),
    PersonRequestError,
> {
    batches.push(observed.id);
    let settled = RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .held_void_entries(&batches)
        .await?;
    let (entry, duplicate) = lock_knowledge_entries(
        write.transaction(),
        tenant_id,
        child_observed.knowledge_id,
        duplicate_id,
        &settled,
    )
    .await?;
    // The entry lock now stops new proposals. A batch that joined since `batches` was read would
    // be locked after the space row, so plan again with it.
    if sweeps_entry(operation, child_observed)
        && entry_batches(write, entry.id)
            .await?
            .iter()
            .any(|batch| !batches.contains(batch))
    {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    let parents = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .locked_ids(&batches)
        .await?;
    if matches!(
        operation,
        WriteOperation::ApprovePersonRequest | WriteOperation::NotMeKnowledge
    ) {
        KnowledgeProposalRepository::builder()
            .connection(write.transaction())
            .build()
            .pending_for_entry_locked(entry.id)
            .await?;
    }
    Ok((parents, entry, duplicate))
}

fn clean_rejection(
    mut rejection: PersonRequestRejection,
    key: &str,
    limit: usize,
) -> Result<(PersonRequestRejection, Vec<String>), PersonRequestError> {
    let from_step_up_page = rejection.from_step_up_page;
    let mut sanitizer = TextSanitizer::new();
    sanitizer.clean_optional(&mut rejection.text, &format!("{key}'s decline reason"));
    if let Some(text) = &rejection.text {
        crate::check_length(text, limit)
            .map_err(|length| PersonRequestError::InvalidReason(Some(length)))?;
    }
    let mut rejection = PersonRequestRejection::new(
        rejection.hash,
        rejection.reason,
        rejection.duplicate_of,
        rejection.text,
    )?;
    rejection.from_step_up_page = from_step_up_page;
    Ok((rejection, sanitizer.into_removals()))
}

pub async fn dismiss_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
) -> Result<PersonRequestWrite, PersonRequestError> {
    let operation = WriteOperation::DismissKnowledge;
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await??;
    caller.person()?;
    let (locked, _, _) = decision_person_request(
        write,
        caller,
        space,
        proposal_id,
        DecisionArgs {
            operation,
            duplicate_of: None,
            quote: None,
            edit_has_content: false,
            allow_needs_click: false,
        },
    )
    .await?;
    if locked.parent.reverses_decision.is_none() {
        let number = locked.parent.number.ok_or(PersonRequestError::NotFound)?;
        return Err(super::request_ask::invalid(
            "proposal",
            message!(
                messages,
                "core-validation-failed-not-reversing-proposal",
                request = MessageValue::Text(format_key(KeyKind::Request, number))
            ),
        ));
    }
    let decision = save_decision(
        write.transaction(),
        caller,
        locked.proposal,
        ("dismissed", None),
        (false, false),
    )
    .await?;
    record_dismissal(write, caller, (&locked.parent, &locked.entry), decision.0);
    let request = finish_decision(
        write,
        caller,
        locked.parent,
        (operation, decision, None),
        false,
    )
    .await?;
    Ok(PersonRequestWrite {
        request,
        removed: Vec::new(),
    })
}

fn record_dismissal(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, entry): (&person_request::Model, &entry::Model),
    decision: Uuid,
) {
    write.record_kind_metadata(
        WriteOperation::DismissKnowledge,
        KNOWLEDGE_DISMISSED,
        &caller.tenant_id,
        (
            vec![
                object_refs("knowledge", entry.id, Some(entry.space_id)),
                object_refs("request", parent.id, parent.space_id),
            ],
            BTreeMap::from([
                ("decision".into(), json!(decision)),
                ("request".into(), json!(parent.id)),
            ]),
        ),
    );
}

pub(super) async fn persist_approval(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, model): (&person_request::Model, proposal::Model),
    applied_entry: &AppliedEntry,
    (relay, spent_step_up): (Option<&RelayContext>, bool),
) -> Result<
    (
        (Uuid, DateTimeWithTimeZone),
        Vec<String>,
        AppliedKnowledgeVersion,
    ),
    PersonRequestError,
> {
    let entry = &applied_entry.entry;
    let version = latest(write.transaction(), entry).await?;
    if applied_entry.published_attachment {
        record_entry_version(
            write,
            caller,
            WriteOperation::AttachKnowledge,
            (entry, &version),
            None,
        );
    }
    let removed = model.action == "delete" && model.base_version != entry.latest_version;
    let action = model.action.clone();
    let edited = model.edited;
    let (proposal_id, proposer) = (model.id, model.requested_by);
    let decision = save_decision(
        write.transaction(),
        caller,
        model,
        ("approved", None),
        (relay.is_some(), spent_step_up),
    )
    .await?;
    let removed_words = record_approval_relay(
        write,
        caller,
        (parent, entry),
        (relay, proposal_id, decision.0, version.version),
    )
    .await?;
    let edited_by = if edited {
        Some(editor_person(write.transaction(), &caller.tenant_id, &caller.person_id).await?)
    } else {
        None
    };
    let applied = AppliedKnowledgeVersion {
        entry_id: entry.id.to_string(),
        version_id: version.id.to_string(),
        version: version.version,
        edited,
        edited_by,
    };
    record_approval(
        write,
        caller,
        parent,
        (entry, version.id, applied_entry.before_rule),
        (
            decision.0,
            action,
            removed,
            relay.is_some(),
            proposer,
            edited,
        ),
    );
    Ok((decision, removed_words, applied))
}

async fn record_approval_relay(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, entry): (&person_request::Model, &entry::Model),
    (relay, proposal_id, decision_id, version): (Option<&RelayContext>, Uuid, Uuid, i64),
) -> Result<Vec<String>, PersonRequestError> {
    let Some(relay) = relay else {
        return Ok(Vec::new());
    };
    relay
        .record(
            write,
            caller,
            RelayTarget::Entry(parent, entry),
            (
                Some(proposal_id),
                decision_id,
                RelayAct::Approve,
                Some((entry.id, version)),
                None,
            ),
        )
        .await?;
    Ok(relay.removed.clone())
}

async fn editor_person(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    person_id: &str,
) -> Result<PersonRequestPerson, PersonRequestError> {
    let names = people_names(tx, tenant_id, slice::from_ref(&person_id.to_owned())).await?;
    Ok(PersonRequestPerson {
        id: person_id.to_owned(),
        name: names.get(person_id).cloned().unwrap_or_default(),
        former: false,
    })
}

/// Reads the applied version recorded for a repeated approval response.
pub async fn read_applied_knowledge_version(
    state: &crate::LibraryState,
    caller: &Caller,
    (proposal_id, version_id, editor_id): (Uuid, Uuid, Option<Uuid>),
) -> Result<Option<AppliedKnowledgeVersion>, PersonRequestError> {
    state
        .run_server_read(async |handle| {
            super::space_access::check_active_person(handle, caller).await?;
            let tx = handle.transaction();
            let Some(proposal) = KnowledgeProposalRepository::builder()
                .connection(tx)
                .build()
                .by_id(&proposal_id.to_string())
                .await?
                .filter(|proposal| proposal.tenant_id.to_string() == caller.tenant_id)
            else {
                return Ok(None);
            };
            let space_id = proposal.space_id.to_string();
            let role = super::space_access::role_in_space(handle, caller, &space_id)
                .await?
                .ok_or(SpaceAccessError::PermissionRequired)?;
            if !READ_ROLES.contains(&role) {
                return Err(SpaceAccessError::PermissionRequired.into());
            }
            let Some(version) = version::Entity::find_by_id(version_id)
                .one(handle.transaction())
                .await?
                .filter(|version| version.knowledge_id == proposal.knowledge_id)
            else {
                return Ok(None);
            };
            let edited_by = if let Some(editor_id) = editor_id {
                let id_str = editor_id.to_string();
                let names = people_names(
                    handle.transaction(),
                    &caller.tenant_id,
                    slice::from_ref(&id_str),
                )
                .await?;
                Some(PersonRequestPerson {
                    name: names.get(&id_str).cloned().unwrap_or_default(),
                    id: id_str,
                    former: false,
                })
            } else {
                None
            };
            Ok(Some(AppliedKnowledgeVersion {
                entry_id: version.knowledge_id.to_string(),
                version_id: version.id.to_string(),
                version: version.version,
                edited: editor_id.is_some(),
                edited_by,
            }))
        })
        .await
}

async fn decision_relay(
    write: &Write<'_>,
    caller: &Caller,
    locked: &LockedProposalChild,
    operation: WriteOperation,
    quote: Option<String>,
) -> Result<Option<RelayContext>, PersonRequestError> {
    let act = if operation == WriteOperation::ApprovePersonRequest {
        RelayAct::Approve
    } else {
        RelayAct::Decline
    };
    let target = RelayTarget::Entry(&locked.parent, &locked.entry);
    let sign_in = if matches!(
        operation,
        WriteOperation::RejectPersonRequest
            | WriteOperation::ApprovePersonRequest
            | WriteOperation::DismissKnowledge
    ) {
        super::request_relays::relay_gate(write, caller, target, (quote.is_some(), act)).await?
    } else {
        None
    };
    // Relay refusals say where the person approves, and this server serves no step-up page.
    if caller.is_agent()
        && operation == WriteOperation::ApprovePersonRequest
        && locked.parent.status == "pending"
        && locked.proposal.status == "pending"
        && super::knowledge_rules::is_rule_change(&locked.entry, &locked.proposal)
    {
        return Err(PersonRequestError::RelayNotAllowed(agent_only(format!(
            "The change to {} isn't approved yet. {}",
            locked.entry.path,
            super::knowledge_rules::RULE_STEP_UP_UNAVAILABLE_DETAIL
        ))));
    }
    super::request_relays::relay_words(write, caller, target, (sign_in, quote, act)).await
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BatchViewedCount {
    pub viewed: u64,
    pub of: u64,
}

#[derive(Clone, Debug)]
pub struct ViewKnowledgeResult {
    pub proposal: Box<KnowledgeProposal>,
    pub batch: BatchViewedCount,
}

/// Counts `viewable` proposals in a projected batch and how many have been viewed.
pub(super) fn batch_view_counts(proposals: &[KnowledgeProposal]) -> BatchViewedCount {
    let mut viewed = 0_u64;
    let mut of = 0_u64;
    for proposal in proposals {
        if proposal
            .decisions
            .iter()
            .any(|decision| decision.operation == "approve_knowledge")
        {
            of += 1;
            if proposal.viewed == Some(true) {
                viewed += 1;
            }
        }
    }
    BatchViewedCount { viewed, of }
}

/// Marks a Knowledge proposal viewed by the calling person at `hash`.
pub async fn view_knowledge(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
    hash: String,
) -> Result<ViewKnowledgeResult, PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::ViewKnowledge,
            CallTarget::Space(space),
        )
        .await??;
    caller.person()?;
    validate_proposal_hash(&hash)?;
    let authorized =
        check_space_membership(write.access(), caller, space, READ_ROLES, false).await?;
    let observed = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(proposal_id)
        .await?
        .filter(|proposal| proposal.space_id == authorized.space.id)
        .ok_or(PersonRequestError::NotFound)?;
    let locked = lock_parent_child(
        write,
        caller,
        &authorized.space.id.to_string(),
        ItemRef::Id(&observed.request_id.to_string()),
        (
            &observed.id.to_string(),
            WriteOperation::ViewKnowledge,
            None,
        ),
    )
    .await?;
    check_hash(write, caller, &locked.parent, &locked.proposal, &hash).await?;
    let person_id = require_stored_id(caller.person_id())?;
    let now = stored_time(write.now_millis()?)?;
    KnowledgeProposalViewRepository::builder()
        .connection(write.transaction())
        .build()
        .upsert(
            (locked.proposal.tenant_id, person_id),
            &[(locked.proposal.id, &hash)],
            now,
        )
        .await?;
    record_view(write, caller, &locked, &hash);
    read_viewed_in_request(
        write.handle(),
        write.state(),
        caller,
        (
            &authorized.space.id.to_string(),
            locked.parent.id,
            locked.proposal.id,
        ),
    )
    .await
}

/// Reads the viewed proposal and its batch counts for an idempotent replay.
pub async fn read_viewed_knowledge(
    state: &crate::LibraryState,
    caller: &Caller,
    space: &str,
    proposal_id: &str,
) -> Result<ViewKnowledgeResult, PersonRequestError> {
    state
        .run_read(
            caller,
            WriteOperation::ViewKnowledge,
            CallTarget::Space(space),
            async |handle| {
                let authorized = check_space_membership(
                    OperationAccess::Read(handle),
                    caller,
                    space,
                    READ_ROLES,
                    false,
                )
                .await?;
                let observed = KnowledgeProposalRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(proposal_id)
                    .await?
                    .filter(|proposal| proposal.space_id == authorized.space.id)
                    .ok_or(PersonRequestError::NotFound)?;
                read_viewed_in_request(
                    handle,
                    state,
                    caller,
                    (
                        &authorized.space.id.to_string(),
                        observed.request_id,
                        observed.id,
                    ),
                )
                .await
            },
        )
        .await
}

async fn read_viewed_in_request(
    handle: crate::OperationHandle<'_>,
    state: &crate::LibraryState,
    caller: &Caller,
    (space_id, request_id, proposal_id): (&str, Uuid, Uuid),
) -> Result<ViewKnowledgeResult, PersonRequestError> {
    let request = person_request_result_mode(
        &caller.tenant_id,
        Some(caller),
        (handle, state),
        (Some(space_id), ItemRef::Id(&request_id.to_string())),
        held_edit::HeldEdits::Shown,
    )
    .await?;
    let batch = batch_view_counts(&request.details.proposals);
    let proposal = request
        .details
        .proposals
        .into_iter()
        .find(|child| child.id == proposal_id.to_string())
        .ok_or(PersonRequestError::NotFound)?;
    Ok(ViewKnowledgeResult {
        proposal: Box::new(proposal),
        batch,
    })
}

fn record_view(write: &mut Write<'_>, caller: &Caller, locked: &LockedProposalChild, hash: &str) {
    let mut entry_ref = object_refs("knowledge", locked.entry.id, Some(locked.entry.space_id));
    entry_ref.version = locked.entry.latest_version;
    if let Some(record) = &mut entry_ref.record {
        record.key = Some(format_key(KeyKind::Knowledge, locked.entry.number));
    }
    let mut req_ref = object_refs("request", locked.parent.id, locked.parent.space_id);
    if let Some(record) = &mut req_ref.record {
        record.key = locked
            .parent
            .number
            .map(|number| format_key(KeyKind::Request, number));
    }
    write.record_kind_metadata(
        WriteOperation::ViewKnowledge,
        KNOWLEDGE_VIEWED,
        &caller.tenant_id,
        (
            vec![entry_ref, req_ref],
            BTreeMap::from([
                ("proposal".into(), json!(locked.proposal.id)),
                ("request".into(), json!(locked.parent.id)),
                ("hash".into(), json!(hash)),
            ]),
        ),
    );
}
