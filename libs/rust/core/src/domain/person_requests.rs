use std::collections::{BTreeMap, BTreeSet};
use std::slice::from_ref;

use chrono::{DateTime, Utc};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use lorebay_types::Secret;

use super::change_reading::close_unneeded;
use super::control_operations::{self, ControlRequest};
use super::id::{encode_task_id, primary_key};
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge::{
    check_version, clean_changes, clean_new_entry, ensure_path_available, insert_entry,
};
use super::knowledge_held_edit::HeldEdits;
use super::knowledge_input::stored_derived_display_name;
use super::knowledge_rebase::{EntrySnapshot, check_edit_version};
use super::person_request_events::request_event_metadata;
use super::person_request_input::{PersonRequestStatus, clean_rationale};
use super::person_request_list::{
    ApprovalValueView, PersonRequestListItem, RequestProjectionMode, RequestWords,
    project_requests, project_requests_at, proposal_outdated,
};
use super::person_request_revisions::revision_of;
use super::request_decide::{HoldAction, host_target, settle_held_voids};
use super::request_routing::{lock_request_space, next_leads};
use super::short_links::{LinkKind, reserve_link_token};
use super::space_access::{READ_ROLES, SpaceAccessError, WRITE_ROLES, check_space, tenant_space};
use super::spaces::{SpaceIdentity, space_identity};
use super::stored_reason::{DecodedText, StoredText};
use super::task_access::{TaskAction, check_task, resolve_task};
use super::time::now_millis;
use super::{KnowledgeError, PersonRequestContent, PersonRequestError, PersonRequestSource};
use crate::domain::stored::{require_stored_id, stored_id, stored_time, wire_time};
use crate::entity::{
    space, space_knowledge as entry, space_knowledge_proposal as proposal,
    space_knowledge_proposal_revision as proposal_revision, space_person_request as person_request,
    space_task,
};
use crate::events::{KNOWLEDGE_PROPOSED, REQUEST_CREATED};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    AgentApprovalRepository, KnowledgeProposalRepository, KnowledgeProposalRevisionRepository,
    KnowledgeRepository, KnowledgeVersionRepository, PersonRequestRepository,
    RequestHoldRepository, SpaceRepository, TaskRepository,
};
use crate::{
    CallTarget, Caller, KindReadAsk, LibrarySettings, LibraryState, OperationHandle, TargetKind,
    TextSanitizer, Write, WriteOperation,
};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequest {
    // Every request write returns one through deep futures; a boxed record keeps their frames small.
    #[serde(flatten)]
    pub details: Box<PersonRequestListItem>,
    pub from_task_id: Option<Secret<String>>,
    pub from_task_key: Option<String>,
    pub decided_by: Option<String>,
    pub decided_at: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SubmittedPersonRequest<R = PersonRequest> {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
    /// The request's web address, given with `say`.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(flatten)]
    pub person_request: R,
    pub proposal_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_title: Option<String>,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

pub async fn submit_person_request(
    write: &mut Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
    content: PersonRequestContent,
) -> Result<SubmittedPersonRequest, PersonRequestError> {
    submit_person_requests(write, caller, source, vec![content])
        .await?
        .pop()
        .ok_or(PersonRequestError::EmptyBatch)
}

pub async fn submit_person_request_with_space(
    write: &mut Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
    content: PersonRequestContent,
) -> Result<(SubmittedPersonRequest, SpaceIdentity), PersonRequestError> {
    let request = submit_person_request(write, caller, source, content).await?;
    let space = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .space_of(&caller.tenant_id, &request.person_request.details.id)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    Ok((
        request,
        space_identity(write.handle(), &space.to_string()).await?,
    ))
}

pub async fn read_person_request_in_namespace(
    state: &LibraryState,
    caller: &Caller,
    request_ref: &str,
) -> Result<PersonRequest, PersonRequestError> {
    read_person_request_in_namespace_with_space(state, caller, request_ref, false)
        .await
        .map(|(request, _)| request)
}

/// Reads a request and its space by ID or unique readable key. MCP request reads admit archive receipts.
pub async fn read_person_request_in_namespace_with_space(
    state: &LibraryState,
    caller: &Caller,
    request_ref: &str,
    archive_receipts: bool,
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    let ItemRef::Key(number) = ItemRef::parse(KeyKind::Request, request_ref) else {
        return read_person_request_by_id_mode(state, caller, request_ref, archive_receipts).await;
    };
    let request_id = state
        .run_server_read(async |handle| {
            super::space_access::check_active_person(handle, caller).await?;
            let agent = if caller.is_agent() {
                Some(require_stored_id(caller.agent()?)?)
            } else {
                None
            };
            let rows = PersonRequestRepository::builder()
                .token_space(caller.token_space())
                .connection(handle.transaction())
                .build()
                .namespace_key(
                    (&caller.tenant_id, caller.person_id()),
                    agent,
                    number,
                    archive_receipts,
                )
                .await?;
            match rows.as_slice() {
                [row] => Ok(row.id.to_string()),
                [] => Err(PersonRequestError::NotFound),
                _ => Err(PersonRequestError::AmbiguousKey),
            }
        })
        .await?;
    read_person_request_by_id_mode(state, caller, &request_id, archive_receipts).await
}

pub async fn read_person_request(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
) -> Result<PersonRequest, PersonRequestError> {
    let request = read_in_space(state, caller, space, key).await?;
    if close_unneeded(state, caller, &request).await? {
        return read_in_space(state, caller, space, key).await;
    }
    Ok(request)
}

async fn read_in_space(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
) -> Result<PersonRequest, PersonRequestError> {
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Space(space),
            async |handle| {
                let item = ItemRef::parse(KeyKind::Request, key);
                let (mut request, _) =
                    request_in_space_mode((handle, state), caller, space, item, HeldEdits::Shown)
                        .await?;
                add_kind_details((handle, state), caller, &mut request).await?;
                Ok(request)
            },
        )
        .await
}

/// Reads a request by its ID alone, with its space, as `read_person_request` would; one in no space the caller can read is `NotFound`.
pub async fn read_person_request_by_id(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    read_person_request_by_id_mode(state, caller, request_id, false).await
}

/// Reads an MCP request by ID, including archive receipts, without closing an unneeded request.
pub async fn read_person_request_snapshot(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    read_by_id(state, caller, request_id, true).await
}

async fn read_person_request_by_id_mode(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
    archive_receipt: bool,
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    let read = read_by_id(state, caller, request_id, archive_receipt).await?;
    if close_unneeded(state, caller, &read.0).await? {
        return read_by_id(state, caller, request_id, archive_receipt).await;
    }
    Ok(read)
}

async fn read_by_id(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
    archive_receipt: bool,
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Object(TargetKind::Request, request_id),
            async |handle| {
                let (mut request, space) = read_request_in_tenant_mode(
                    (handle, state),
                    caller,
                    request_id,
                    (HeldEdits::Shown, archive_receipt),
                )
                .await
                .map_err(unknown_request)?;
                add_kind_details((handle, state), caller, &mut request).await?;
                Ok((request, space))
            },
        )
        .await
}

/// Reads a withdrawal replay with the caller's current request access.
pub async fn read_person_request_after_withdrawal(
    state: &LibraryState,
    caller: &Caller,
    request_id: &str,
) -> Result<PersonRequest, PersonRequestError> {
    state
        .run_read(
            caller,
            WriteOperation::WithdrawRequest,
            CallTarget::Object(TargetKind::Request, request_id),
            async |handle| {
                if let Some(row) = PersonRequestRepository::builder()
                    .token_space(caller.token_space())
                    .connection(handle.transaction())
                    .build()
                    .by_id(request_id)
                    .await?
                    && row.status == "withdrawn"
                    && super::person_request_withdraw::asking_join(caller, &row)
                {
                    let space = row.space_id.map(|id| id.to_string());
                    super::person_request_withdraw::check_join_withdrawal_access(
                        OperationAccess::Read(handle),
                        caller,
                        &row,
                    )
                    .await?;
                    return person_request_result(
                        &caller.tenant_id,
                        Some(caller),
                        (handle, state),
                        space.as_deref(),
                        ItemRef::Id(request_id),
                    )
                    .await;
                }
                read_request_in_tenant((handle, state), caller, request_id)
                    .await
                    .map(|(request, _)| request)
            },
        )
        .await
        .map_err(unknown_request)
}

/// Reads a proposal's actual parent for callers retaining the child identity, including idempotent submissions.
pub async fn read_person_request_by_proposal_id(
    state: &LibraryState,
    caller: &Caller,
    proposal_id: &str,
) -> Result<(PersonRequest, SpaceIdentity), PersonRequestError> {
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Object(TargetKind::KnowledgeProposal, proposal_id),
            async |handle| {
                let child = KnowledgeProposalRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(proposal_id)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                read_request_in_tenant((handle, state), caller, &child.request_id.to_string())
                    .await
                    .and_then(|(request, space)| {
                        Ok((request, space.ok_or(PersonRequestError::NotFound)?))
                    })
            },
        )
        .await
}

/// Reads a submission batch by its recorded proposal identities in one snapshot.
pub async fn read_submitted_person_requests(
    state: &LibraryState,
    caller: &Caller,
    ids: &[Uuid],
) -> Result<Vec<SubmittedPersonRequest<crate::RequestRead<PersonRequest>>>, PersonRequestError> {
    state
        .run_read(caller, "get_request", CallTarget::None, async |handle| {
            let proposals = KnowledgeProposalRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_ids(ids)
                .await?;
            let parents = proposals
                .iter()
                .map(|row| row.request_id)
                .collect::<BTreeSet<_>>();
            let parents = Vec::from_iter(parents);
            let mut rows = PersonRequestRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_ids(&parents)
                .await?;
            rows.sort_by_key(|row| {
                ids.iter().position(|id| {
                    proposals
                        .iter()
                        .any(|proposal| proposal.id == *id && proposal.request_id == row.id)
                })
            });
            for space in rows
                .iter()
                .filter_map(|row| row.space_id)
                .collect::<BTreeSet<_>>()
            {
                check_space(
                    OperationAccess::Read(handle),
                    caller,
                    &space.to_string(),
                    READ_ROLES,
                )
                .await?;
            }
            let selected = select_proposal_ids(ids, &rows, &proposals);
            let task = match rows.first().and_then(|row| row.from_task_id) {
                Some(task) => {
                    TaskRepository::builder()
                        .connection(handle.transaction())
                        .build()
                        .by_id(&task.to_string())
                        .await?
                }
                None => None,
            };
            let read = project_submissions((handle, state), caller, &rows, selected, task.as_ref())
                .await?;
            present_submissions((handle, state), caller, read).await
        })
        .await
}

async fn present_submissions(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    read: Vec<SubmittedPersonRequest>,
) -> Result<Vec<SubmittedPersonRequest<crate::RequestRead<PersonRequest>>>, PersonRequestError> {
    let words = super::request_reads::task_request_words((state, handle.transaction()), caller)
        .await
        .map_err(super::agent_waiting_list::audience_refusal)?;
    Ok(read
        .into_iter()
        .map(|mut item| {
            let request = if let Some(words) = &words {
                item.say = None;
                item.address = None;
                item.task_title = None;
                item.removed.clear();
                super::request_reads::waiting_read(&item.person_request.details, words)
            } else {
                append_rule_step_up_note(&mut item, state.settings());
                crate::RequestRead::Full(item.person_request)
            };
            SubmittedPersonRequest {
                person_request: request,
                proposal_ids: item.proposal_ids,
                say: item.say,
                address: item.address,
                task_title: item.task_title,
                removed: item.removed,
            }
        })
        .collect())
}

fn select_proposal_ids(
    ids: &[Uuid],
    rows: &[person_request::Model],
    proposals: &[proposal::Model],
) -> Vec<Vec<String>> {
    rows.iter()
        .map(|row| {
            ids.iter()
                .filter(|id| {
                    proposals
                        .iter()
                        .any(|proposal| proposal.id == **id && proposal.request_id == row.id)
                })
                .map(ToString::to_string)
                .collect()
        })
        .collect()
}

/// Adds what only the parties of an open request see, on a read of it alone.
async fn add_kind_details(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    request: &mut PersonRequest,
) -> Result<(), PersonRequestError> {
    let details = &mut *request.details;
    if details.kind == "proposal"
        && details
            .target
            .as_ref()
            .is_some_and(|target| target.kind == "goal")
    {
        return Box::pin(super::goals::goal_proposal_detail(
            (handle, state, caller),
            details,
        ))
        .await;
    }
    add_approval_details((handle, state), caller, request).await
}

async fn add_approval_details(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    request: &mut PersonRequest,
) -> Result<(), PersonRequestError> {
    let details = &mut *request.details;
    let Some(RequestWords::Approval(words)) = details.words.as_mut() else {
        return Ok(());
    };
    if details.status != PersonRequestStatus::Pending {
        return Ok(());
    }
    let waits_on = details.waits_on.as_ref();
    let decider =
        !caller.is_agent() && waits_on.is_some_and(|person| person.id == caller.person_id());
    let Some(row) = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(handle.transaction())
        .build()
        .by_id(&details.id)
        .await?
    else {
        return Ok(());
    };
    if !is_party(caller, &row) {
        return Ok(());
    }
    if row.operation.is_some() {
        add_control_target((handle.transaction(), state), caller, &row, request).await?;
        return Ok(());
    }
    let kinds = &state.settings().request_kinds;
    let Some(kind) = row.host_kind.as_deref().and_then(|name| kinds.get(name)) else {
        return Ok(());
    };
    let catalogs = &state.settings().catalogs;
    let target = host_target(&row, catalogs)?;
    let ask = KindReadAsk::builder()
        .request_id(row.id)
        .reader(caller)
        .target(target.as_ref())
        .build();
    if let Some(shown) = kind.details(handle.transaction(), &ask).await? {
        for item in shown.values {
            let name = decode_request_text(item.name, catalogs, "values.name")?;
            let value = decode_request_text(item.value, catalogs, "values.value")?;
            words.values.push(ApprovalValueView {
                name: name.text,
                name_code: name.code,
                name_values: name.values,
                value: value.text,
                value_code: value.code,
                value_values: value.values,
            });
        }
        if let Some(already_holds) = shown.already_holds.filter(|_| decider) {
            let decoded = decode_request_text(already_holds, catalogs, "already_holds")?;
            details.already_holds = Some(decoded.text);
            details.already_holds_code = decoded.code;
            details.already_holds_values = decoded.values;
        }
    }
    Ok(())
}

fn decode_request_text(
    text: crate::RequestText,
    catalogs: &lorebay_messages::Catalogs,
    field: &'static str,
) -> Result<DecodedText, PersonRequestError> {
    match text {
        crate::RequestText::Plain(plain) => Ok(DecodedText::plain(plain)),
        crate::RequestText::Coded { code, words } => {
            let stored = StoredText::validate(catalogs, &code, &words, field)
                .map_err(|error| PersonRequestError::Internal(anyhow::anyhow!("{error}")))?;
            Ok(DecodedText::coded(&stored, catalogs))
        }
    }
}

/// Call only for the asking agent's initial answer or a party's open-request read.
pub(super) async fn add_control_target(
    (transaction, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    row: &person_request::Model,
    request: &mut PersonRequest,
) -> Result<(), PersonRequestError> {
    if row.details.is_some()
        && let Some(control) = control_operations::of(state.settings(), row)?
    {
        request.details.target = control
            .target(transaction, Some(caller), &ControlRequest::from(row))
            .await?;
    }
    Ok(())
}

/// The asking agent, or a person the request is asked for or waits on.
pub(super) fn is_party(caller: &Caller, row: &person_request::Model) -> bool {
    if caller.is_agent() {
        return is_asking_agent(caller, row);
    }
    stored_id(caller.person_id()).is_some_and(|person| person_is_party(person, row))
}

pub(super) fn person_is_party(person: Uuid, row: &person_request::Model) -> bool {
    row.requested_by == person || row.waits_on == Some(person)
}

/// A private change's decision and withdrawal words go to its parties alone, on every read.
pub(super) fn withhold_change_words(row: &mut person_request::Model, party: bool) {
    if party
        || row.operation.is_none()
        || row.details.is_none()
        || super::control_knowledge::erase_target(row).is_some()
    {
        return;
    }
    row.resolution_text = None;
    (row.reason, row.reason_code, row.reason_values) = (None, None, None);
    // A server's withdrawal without its words would read as the asker's own, so it names no one.
    if row.cause.take().is_some() {
        row.decided_by = None;
    }
}

/// An unnamed agent asked nothing, though a person's request names no agent either.
pub(super) fn is_asking_agent(caller: &Caller, row: &person_request::Model) -> bool {
    caller
        .agent_id()
        .is_some_and(|agent| row.requester_agent_id == Some(agent))
}

pub(super) fn is_approved_archive(row: &person_request::Model) -> bool {
    row.operation.as_deref() == Some("archive_space")
        && row.resolution_decision.as_deref() == Some("approve_request")
}

pub(super) async fn reads_archive_approval(
    handle: OperationHandle<'_>,
    caller: &Caller,
    row: &person_request::Model,
) -> Result<bool, PersonRequestError> {
    let Some(space) = row.space_id.filter(|_| {
        is_approved_archive(row)
            && is_asking_agent(caller, row)
            && stored_id(caller.person_id()) == Some(row.requested_by)
    }) else {
        return Ok(false);
    };
    let tenant = require_stored_id(&caller.tenant_id)?;
    Ok(
        crate::read_roles_in_spaces(handle.transaction(), tenant, row.requested_by, &[space])
            .await?
            .contains_key(&space),
    )
}

pub(crate) async fn reads_archive_target(
    handle: OperationHandle<'_>,
    caller: &Caller,
    target: CallTarget<'_>,
) -> anyhow::Result<bool> {
    let CallTarget::Object(TargetKind::Request, id) = target else {
        return Ok(false);
    };
    let row = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, id)
        .await?;
    match row {
        Some(row) => Ok(reads_archive_approval(handle, caller, &row).await?),
        None => Ok(false),
    }
}

pub(super) async fn read_request_in_tenant(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    request_id: &str,
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    read_request_in_tenant_with_held_edits((handle, state), caller, request_id, HeldEdits::Hidden)
        .await
}

pub(super) async fn read_request_in_tenant_with_held_edits(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    request_id: &str,
    held_edits: HeldEdits,
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    read_request_in_tenant_mode((handle, state), caller, request_id, (held_edits, false)).await
}

async fn read_request_in_tenant_mode(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    request_id: &str,
    (held_edits, archive_receipt): (HeldEdits, bool),
) -> Result<(PersonRequest, Option<SpaceIdentity>), PersonRequestError> {
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let row = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(handle.transaction())
        .build()
        .read_in_tenant(&caller.tenant_id, request_id)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let receipt = archive_receipt && reads_archive_approval(handle, caller, &row).await?;
    if let Some(space) = row.space_id.filter(|_| !receipt) {
        return request_in_space_mode(
            (handle, state),
            caller,
            &space.to_string(),
            ItemRef::Id(request_id),
            held_edits,
        )
        .await
        .map(|(request, space)| (request, Some(space)));
    }
    super::space_access::check_active_person(handle, caller)
        .await
        .map_err(|err| unknown_request(err.into()))?;
    if let Some(error) =
        super::space_access::token_outside_space(handle.transaction(), caller, None).await?
    {
        return Err(error.into());
    }
    if caller.is_agent() && !is_asking_agent(caller, &row) {
        return Err(PersonRequestError::NotFound);
    }
    let now = super::live_database_now(handle.transaction()).await?;
    let mut request = project_request_result_mode(
        &caller.tenant_id,
        Some(caller),
        (handle, state),
        &row,
        (now, held_edits),
    )
    .await?;
    let space = request.details.space.clone();
    if receipt && space.is_none() {
        request.details.short_link = None;
    }
    Ok((request, space))
}

/// Said of a request with a waiting Rule change, which this server offers no way to approve.
pub fn rule_words(settings: &LibrarySettings, request: &PersonRequest) -> Option<&'static str> {
    if super::step_ups::step_up_served(settings) {
        return None;
    }
    let waiting =
        request.details.proposals.iter().any(|proposal| {
            proposal.status == PersonRequestStatus::Pending && proposal.rule_change
        });
    waiting.then_some(super::knowledge_rules::RULE_STEP_UP_UNAVAILABLE_DETAIL)
}

enum SubmissionContent {
    Request(PersonRequestContent),
    StagedCreate {
        entry: Box<entry::Model>,
        changes: super::KnowledgeChanges,
    },
}

pub async fn submit_person_requests(
    write: &mut Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
    contents: Vec<PersonRequestContent>,
) -> Result<Vec<SubmittedPersonRequest>, PersonRequestError> {
    let operation = WriteOperation::SubmitPersonRequest;
    write
        .begin_operation(caller, operation, call_target(source))
        .await??;
    if contents.is_empty() {
        return Err(PersonRequestError::EmptyBatch);
    }
    let (space, task) = submission_space(write, caller, source).await?;
    let contents = contents
        .into_iter()
        .map(SubmissionContent::Request)
        .collect();
    submit_batches(write, caller, operation, (&space, task.as_ref()), contents).await
}

pub(super) async fn submit_in_space(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    space: &str,
    content: PersonRequestContent,
) -> Result<SubmittedPersonRequest, KnowledgeError> {
    Box::pin(submit_batches(
        write,
        caller,
        operation,
        (space, None),
        vec![SubmissionContent::Request(content)],
    ))
    .await
    .map_err(knowledge_error)?
    .pop()
    .ok_or_else(|| anyhow::anyhow!("Submitted proposal missing").into())
}

pub(super) async fn submit_staged_create(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    space: &str,
    (entry, changes): (entry::Model, super::KnowledgeChanges),
) -> Result<SubmittedPersonRequest, KnowledgeError> {
    Box::pin(submit_batches(
        write,
        caller,
        operation,
        (space, None),
        vec![SubmissionContent::StagedCreate {
            entry: Box::new(entry),
            changes,
        }],
    ))
    .await
    .map_err(knowledge_error)?
    .pop()
    .ok_or_else(|| anyhow::anyhow!("Submitted proposal missing").into())
}

async fn submit_batches(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    (space, task): (&str, Option<&space_task::Model>),
    contents: Vec<SubmissionContent>,
) -> Result<Vec<SubmittedPersonRequest>, PersonRequestError> {
    let task_id = task.map(|task| task.id);
    let batches = prepare_batches(write, caller, operation, (space, task_id), contents).await?;
    persist_batches(write, &batches).await?;
    let mut rows = Vec::new();
    let mut selected = Vec::new();
    let mut removals = Vec::new();
    let mut recheck_rule = Vec::new();
    for batch in batches {
        removals.push(batch.removed);
        recheck_rule.push(!batch.opened && batch.rule_change);
        let parent = batch.parent;
        let ids: Vec<_> = batch
            .proposals
            .iter()
            .map(|proposal| proposal.id.to_string())
            .collect();
        let refs = vec![object_refs("request", parent.id, parent.space_id)];
        write.record_kind(
            operation,
            KNOWLEDGE_PROPOSED,
            &caller.tenant_id,
            refs.clone(),
        );
        if batch.opened {
            let metadata = request_event_metadata(&parent, REQUEST_CREATED, false);
            write.record_kind_metadata(
                operation,
                REQUEST_CREATED,
                &caller.tenant_id,
                (refs, metadata),
            );
        }
        rows.push(parent);
        selected.push(ids);
    }
    pass_reopened_rule_parents(write, &caller.tenant_id, &mut rows, &recheck_rule).await?;
    let mut results = project_submissions(
        (write.handle(), write.state()),
        caller,
        &rows,
        selected,
        task,
    )
    .await?;
    word_submissions(write, caller, &mut results, &rows).await?;
    for (result, removed) in results.iter_mut().zip(removals) {
        result.removed = removed;
    }
    Ok(results)
}

async fn word_submissions(
    write: &Write<'_>,
    caller: &Caller,
    results: &mut [SubmittedPersonRequest],
    rows: &[person_request::Model],
) -> Result<(), PersonRequestError> {
    let settings = write.state().settings();
    let shared = super::request_ask::answers_shared_channel(write, caller).await?;
    for (result, row) in results.iter_mut().zip(rows) {
        if !shared {
            (result.say, result.address) = super::request_ask::waiting_words(
                write,
                caller,
                row,
                crate::RequestWordClass::Look,
            )
            .await?
            .unzip();
        }
        append_rule_step_up_note(result, settings);
    }
    Ok(())
}

async fn pass_reopened_rule_parents(
    write: &mut Write<'_>,
    tenant: &str,
    rows: &mut [person_request::Model],
    recheck_rule: &[bool],
) -> Result<(), PersonRequestError> {
    if !recheck_rule.iter().any(|check| *check) {
        return Ok(());
    }
    let Some(space_id) = rows.first().and_then(|row| row.space_id) else {
        return Ok(());
    };
    let mut targets: Vec<_> = rows
        .iter_mut()
        .zip(recheck_rule)
        .filter_map(|(row, check)| check.then_some(row))
        .collect();
    super::request_routing::pass_rule_requests(write, tenant, space_id, &mut targets).await?;
    Ok(())
}

fn append_rule_step_up_note(submitted: &mut SubmittedPersonRequest, settings: &LibrarySettings) {
    let Some(note) = rule_words(settings, &submitted.person_request) else {
        return;
    };
    match &mut submitted.say {
        Some(say) => {
            say.push(' ');
            say.push_str(note);
        }
        None => submitted.say = Some(note.to_owned()),
    }
}

pub(super) fn knowledge_error(error: PersonRequestError) -> KnowledgeError {
    match error {
        PersonRequestError::Access(error) => KnowledgeError::Access(error),
        PersonRequestError::Caller(error) => KnowledgeError::Caller(error),
        PersonRequestError::Database(error) => KnowledgeError::Database(error),
        PersonRequestError::Input(error) => KnowledgeError::Input(error),
        PersonRequestError::Knowledge(error) => error,
        PersonRequestError::NameTaken => KnowledgeError::NameTaken { deleted: false },
        PersonRequestError::NotFound => KnowledgeError::NotFound,
        other => KnowledgeError::Internal(other.into()),
    }
}

fn clean_proposal(
    write: &Write<'_>,
    operation: WriteOperation,
    content: SubmissionContent,
    (caller, sanitizer, location): (&Caller, &mut TextSanitizer, &str),
    (entries, snapshots): (&[entry::Model], &BTreeMap<Uuid, EntrySnapshot>),
) -> Result<SubmissionContent, PersonRequestError> {
    let SubmissionContent::Request(content) = content else {
        return Ok(content);
    };
    let texts = &write.state().settings().core.texts;
    Ok(SubmissionContent::Request(match content {
        PersonRequestContent::Create { entry, rationale } => PersonRequestContent::Create {
            entry: clean_new_entry(entry, sanitizer, location, texts)?,
            rationale: clean_rationale(caller, rationale, sanitizer, location, texts.title)?,
        },
        PersonRequestContent::Change {
            target,
            changes,
            rationale,
        } => {
            let measure = if operation == WriteOperation::RollBackKnowledgeEntry {
                None
            } else {
                let entry = target_entry(&target.target, entries)?;
                Some(
                    snapshots
                        .get(&entry.id)
                        .ok_or_else(|| anyhow::anyhow!("Knowledge change snapshot is missing"))?,
                )
            };
            PersonRequestContent::Change {
                target,
                changes: clean_changes(
                    changes,
                    sanitizer,
                    location,
                    measure.map(|snapshot| (Some(snapshot), texts)),
                )?,
                rationale: clean_rationale(caller, rationale, sanitizer, location, texts.title)?,
            }
        }
        PersonRequestContent::Delete { target, rationale } => PersonRequestContent::Delete {
            target,
            rationale: clean_rationale(caller, rationale, sanitizer, location, texts.title)?,
        },
    }))
}

async fn proposal_snapshots(
    write: &Write<'_>,
    operation: WriteOperation,
    contents: &[SubmissionContent],
    entries: &[entry::Model],
) -> Result<BTreeMap<Uuid, EntrySnapshot>, PersonRequestError> {
    if operation == WriteOperation::RollBackKnowledgeEntry {
        return Ok(BTreeMap::new());
    }
    let mut targets = BTreeMap::new();
    for content in contents {
        if let SubmissionContent::Request(PersonRequestContent::Change { target, .. }) = content {
            let entry = target_entry(&target.target, entries)?;
            targets.insert(entry.id, entry);
        }
    }
    let pairs: Vec<_> = targets
        .values()
        .filter_map(|entry| Some((entry.id, entry.latest_version?)))
        .collect();
    let versions: BTreeMap<_, _> = KnowledgeVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .by_pairs(&pairs)
        .await?
        .into_iter()
        .filter(|version| version.kind == "content")
        .map(|version| (version.knowledge_id, version))
        .collect();
    targets
        .into_iter()
        .map(|(id, entry)| {
            let content = versions.get(&id);
            if entry.latest_version.is_some() && content.is_none() {
                return Err(anyhow::anyhow!("Knowledge content version is missing").into());
            }
            Ok((
                id,
                EntrySnapshot {
                    version: entry.latest_version,
                    path: entry.path,
                    display_name: entry.display_name,
                    summary: content.and_then(|version| version.summary.clone()),
                    content: content.and_then(|version| version.content.clone()),
                    file_ids: content.and_then(|version| version.file_ids.clone()),
                    rule: entry.rule,
                },
            ))
        })
        .collect()
}

async fn prepare_batches(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    (space, task_id): (&str, Option<Uuid>),
    contents: Vec<SubmissionContent>,
) -> Result<Vec<PreparedBatch>, PersonRequestError> {
    let settled = held_void_entries(write, caller, task_id).await?;
    let entries = lock_targets(write.transaction(), space, &contents, &settled).await?;
    refuse_deleted_delete_targets(write, caller, &contents, &entries).await?;
    let snapshots = proposal_snapshots(write, operation, &contents, &entries).await?;
    let parents = submission_parents(write, caller, space, task_id, contents.len()).await?;
    let mut contents = contents.into_iter();
    let mut batches = Vec::new();
    let is_agent = caller.is_agent();
    for parent in parents {
        let count = if is_agent { contents.len() } else { 1 };
        let batch: Vec<_> = contents.by_ref().take(count).collect();
        if !is_agent
            && let [
                SubmissionContent::Request(PersonRequestContent::Change {
                    target, changes, ..
                }),
            ] = batch.as_slice()
        {
            let entry = target_entry(&target.target, &entries)?;
            check_edit_version(write, &entry, target.version, changes).await?;
        }
        batches.push(
            prepare_batch(
                write,
                caller,
                (operation, parent),
                batch,
                (&entries, &snapshots),
            )
            .await?,
        );
    }
    Ok(batches)
}

async fn refuse_deleted_delete_targets(
    write: &Write<'_>,
    caller: &Caller,
    contents: &[SubmissionContent],
    entries: &[entry::Model],
) -> Result<(), PersonRequestError> {
    for content in contents {
        if let SubmissionContent::Request(PersonRequestContent::Delete { target, .. }) = content
            && let Ok(entry) = target_entry(&target.target, entries)
            && entry.deleted_at.is_some()
        {
            return Err(super::knowledge::entry_removed_error(
                write.state(),
                write.transaction(),
                caller,
                entry,
            )
            .await
            .into());
        }
    }
    Ok(())
}

pub(super) async fn persist_batches(
    write: &mut Write<'_>,
    batches: &[PreparedBatch],
) -> Result<(), PersonRequestError> {
    let mut arrivals = Vec::new();
    let mut tenant_id = None;
    for batch in batches {
        if batch.opened
            && let Some(person_id) = batch.parent.waits_on
        {
            tenant_id = Some(batch.parent.tenant_id);
            arrivals.push(super::request_arrivals::NewArrival::request(
                batch.parent.space_id,
                person_id,
                batch.parent.id,
                batch.parent.from_task_id,
                batch.parent.created_at,
            ));
        }
    }
    let parents = batches
        .iter()
        .filter(|batch| batch.opened)
        .map(|batch| batch.parent.clone().into_active_model())
        .collect();
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(parents)
        .await?;
    persist_proposal_rows(write, batches).await?;
    for proposal in batches.iter().flat_map(|batch| &batch.proposals) {
        super::knowledge_files::place_proposal_files(write.transaction(), proposal)
            .await
            .map_err(KnowledgeError::from)?;
    }
    if let Some(tenant_id) = tenant_id {
        write.queue_arrivals(tenant_id, arrivals);
    }
    Ok(())
}

pub(super) async fn replay_knowledge_submission(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    id: Uuid,
) -> Result<SubmittedPersonRequest, KnowledgeError> {
    let tx = handle.transaction();
    let tenant = require_stored_id(&caller.tenant_id)?;
    let child = KnowledgeProposalRepository::builder()
        .connection(tx)
        .build()
        .in_tenant_by_id(tenant, id, None)
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    let parent = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .read_in_tenant(&caller.tenant_id, &child.request_id.to_string())
        .await?
        .ok_or(KnowledgeError::NotFound)?;
    project_submissions(
        (handle, state),
        caller,
        &[parent],
        vec![vec![id.to_string()]],
        None,
    )
    .await
    .map_err(knowledge_error)?
    .pop()
    .ok_or(KnowledgeError::NotFound)
}

async fn persist_proposal_rows(
    write: &Write<'_>,
    batches: &[PreparedBatch],
) -> Result<(), PersonRequestError> {
    let replaced_ids: BTreeSet<_> = batches
        .iter()
        .flat_map(|batch| &batch.replaced)
        .map(|proposal| proposal.id)
        .collect();
    let proposals: Vec<_> = batches
        .iter()
        .flat_map(|batch| &batch.proposals)
        .filter(|proposal| !replaced_ids.contains(&proposal.id))
        .cloned()
        .map(IntoActiveModel::into_active_model)
        .collect();
    let revisions_repo = KnowledgeProposalRevisionRepository::builder()
        .connection(write.transaction())
        .build();
    let proposals_repo = KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build();
    if !proposals.is_empty() {
        proposals_repo.insert_many(proposals).await?;
    }
    let revisions: Vec<_> = batches
        .iter()
        .flat_map(|batch| batch.revisions.iter().cloned())
        .collect();
    revisions_repo.insert_many(revisions).await?;
    // Each replaced proposal carries its own updated revision, base and content columns.
    for replaced in batches.iter().flat_map(|batch| &batch.replaced) {
        proposals_repo
            .update(replaced.clone().into_active_model().reset_all())
            .await?;
    }
    Ok(())
}

async fn project_submissions(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    rows: &[person_request::Model],
    selected: Vec<Vec<String>>,
    task: Option<&space_task::Model>,
) -> Result<Vec<SubmittedPersonRequest>, PersonRequestError> {
    let deciders = rows
        .iter()
        .filter_map(|row| row.decided_by.map(|id| id.to_string()))
        .collect::<Vec<_>>();
    let names =
        super::people::people_names(handle.transaction(), &caller.tenant_id, &deciders).await?;
    Ok(project_requests(
        (handle, state),
        &caller.tenant_id,
        Some(caller),
        rows,
        RequestProjectionMode::Full,
    )
    .await?
    .into_iter()
    .zip(rows)
    .zip(selected)
    .map(|((details, row), proposal_ids)| {
        let decider = row
            .decided_by
            .and_then(|id| names.get(&id.to_string()).cloned());
        let (decided_by, decided_at) = decided(row, &details, decider);
        SubmittedPersonRequest {
            say: None,
            address: None,
            person_request: PersonRequest {
                details: Box::new(details),
                from_task_id: task.map(|task| encode_task_id(task.random_id).into()),
                from_task_key: task.map(|task| format_key(KeyKind::Task, task.number)),
                decided_by,
                decided_at,
            },
            removed: Vec::new(),
            proposal_ids,
            task_title: task.map(|task| task.title.clone()),
        }
    })
    .collect())
}

/// The entries a due Not me on the task's open batch writes when this submission settles it.
async fn held_void_entries(
    write: &Write<'_>,
    caller: &Caller,
    task_id: Option<Uuid>,
) -> Result<BTreeSet<Uuid>, PersonRequestError> {
    let Some(task) = task_id.filter(|_| caller.is_agent()) else {
        return Ok(BTreeSet::new());
    };
    let Some(open) = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .open_task(task)
        .await?
    else {
        return Ok(BTreeSet::new());
    };
    Ok(RequestHoldRepository::builder()
        .connection(write.transaction())
        .build()
        .held_void_entries(&[open.id])
        .await?)
}

async fn submission_parents(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    task_id: Option<Uuid>,
    count: usize,
) -> Result<Vec<person_request::Model>, PersonRequestError> {
    let requests = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build();
    let existing = if caller.is_agent()
        && let Some(task) = task_id
    {
        requests.open_task(task).await?
    } else {
        None
    };
    let existing = match existing {
        Some(parent) => open_batch(write, caller, space, (parent.id, task_id)).await?,
        None => None,
    };
    let mut parents = Vec::new();
    if let Some(parent) = existing {
        parents.push(parent);
    } else {
        let count = if caller.is_agent() { 1 } else { count };
        for lead in next_leads(
            write.transaction(),
            &caller.tenant_id,
            require_stored_id(space)?,
            count,
        )
        .await?
        {
            // Each parent takes its own token, so they are reserved one at a time.
            let link_token = reserve_link_token(
                write.transaction(),
                LinkKind::Request,
                write.state().settings().core.short_link_tries,
            )
            .await?;
            parents.push(new_parent(
                (&caller.tenant_id, caller.person_id(), caller.agent_id()),
                (space, link_token),
                task_id,
                lead,
                write.now_millis()?,
            )?);
        }
    }
    Ok(parents)
}

/// Locks the task's batch and settles its due Not me, which leaves it pending to take proposals.
/// A proposal joins only its own agent's batch; otherwise the slot is cleared and proposals stay pending.
async fn open_batch(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    (id, task_id): (Uuid, Option<Uuid>),
) -> Result<Option<person_request::Model>, PersonRequestError> {
    let mut parent = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(write.transaction())
        .build()
        .locked(space, ItemRef::Id(&id.to_string()))
        .await?;
    settle_held_voids(write, parent.as_mut_slice(), |_, _| HoldAction::Keep).await?;
    let Some(parent) = parent.filter(|parent| parent.status == "pending") else {
        return Ok(None);
    };
    let same_agent = parent.requester_agent_id == caller.agent_id()
        && Some(parent.requested_by) == stored_id(caller.person_id());
    if !same_agent {
        if let Some(task_id) = task_id {
            PersonRequestRepository::builder()
                .token_space(caller.token_space())
                .connection(write.transaction())
                .build()
                .close_batch(task_id)
                .await?;
        }
        return Ok(None);
    }
    Ok(Some(parent))
}

async fn prepare_batch(
    write: &Write<'_>,
    caller: &Caller,
    (operation, mut parent): (WriteOperation, person_request::Model),
    contents: Vec<SubmissionContent>,
    (entries, snapshots): (&[entry::Model], &BTreeMap<Uuid, EntrySnapshot>),
) -> Result<PreparedBatch, PersonRequestError> {
    let (opened, number) = reserve_parent_number(write, &mut parent).await?;
    let mut models = Vec::new();
    let mut replaced = Vec::new();
    let mut revisions = Vec::new();
    let mut existing = load_own_pending_proposals(write, caller, &parent, opened).await?;
    let mut sanitizer = TextSanitizer::new();
    let location = format!("{}'s proposal", format_key(KeyKind::Request, number));
    let mut cleaned = Vec::with_capacity(contents.len());
    for content in contents {
        let next = clean_proposal(
            write,
            operation,
            content,
            (caller, &mut sanitizer, &location),
            (entries, snapshots),
        )?;
        cleaned.push(next);
    }
    let rules_limit = write.state().settings().core.texts.rules as u64;
    let mut rule_change = false;
    // Creates reserve their K-key and expose each reserved path to the next item.
    for content in cleaned {
        let proposal = proposed_model(
            (write.transaction(), caller, &parent),
            content,
            entries,
            (rules_limit, write.state().settings().core.short_link_tries),
        )
        .await?;
        rule_change |= proposal.new_rule.is_some()
            || entries
                .iter()
                .any(|entry| entry.id == proposal.knowledge_id && entry.rule);
        if let Some(index) = outdated_match(&existing, &proposal, entries) {
            let (updated, revision) = replace_outdated(existing.swap_remove(index), proposal)?;
            revisions.push(revision);
            replaced.push(updated.clone());
            models.push(updated);
        } else {
            models.push(proposal);
        }
    }
    Ok(PreparedBatch {
        parent,
        proposals: models,
        replaced,
        revisions,
        removed: sanitizer.into_removals(),
        opened,
        rule_change,
    })
}

fn parent_space(parent: &person_request::Model) -> Result<Uuid, PersonRequestError> {
    Ok(parent
        .space_id
        .ok_or_else(|| anyhow::anyhow!("Proposal parent request has no space"))?)
}

async fn reserve_parent_number(
    write: &Write<'_>,
    parent: &mut person_request::Model,
) -> Result<(bool, i64), PersonRequestError> {
    let parent_space_id = parent_space(parent)?;
    let opened = parent.number == Some(0);
    // The existing counter allocator reserves each parent number before its child identities.
    if opened {
        parent.number = Some(
            SpaceRepository::builder()
                .connection(write.transaction())
                .build()
                .take_number(
                    &parent_space_id.to_string(),
                    space::Column::NextPersonRequestNumber,
                )
                .await?,
        );
    }
    let number = parent
        .number
        .ok_or_else(|| anyhow::anyhow!("Proposal parent request has no number"))?;
    Ok((opened, number))
}

async fn load_own_pending_proposals(
    write: &Write<'_>,
    caller: &Caller,
    parent: &person_request::Model,
    opened: bool,
) -> Result<Vec<proposal::Model>, PersonRequestError> {
    if opened || !caller.is_agent() {
        return Ok(Vec::new());
    }
    let person = stored_id(caller.person_id());
    let agent = caller.agent_id();
    Ok(KnowledgeProposalRepository::builder()
        .connection(write.transaction())
        .build()
        .children(&[parent.id])
        .await?
        .into_iter()
        .map(|(child, _)| child)
        .filter(|child| {
            child.status == "pending"
                && Some(child.requested_by) == person
                && child.requester_agent_id == agent
        })
        .collect())
}

fn outdated_match(
    existing: &[proposal::Model],
    fresh: &proposal::Model,
    entries: &[entry::Model],
) -> Option<usize> {
    let entry = entries
        .iter()
        .find(|entry| entry.id == fresh.knowledge_id)?;
    existing
        .iter()
        .position(|old| old.knowledge_id == fresh.knowledge_id && proposal_outdated(old, entry))
}

fn replace_outdated(
    mut old: proposal::Model,
    fresh: proposal::Model,
) -> Result<(proposal::Model, proposal_revision::Model), PersonRequestError> {
    let revision = revision_of(&old);
    old.action = fresh.action;
    old.base_version = fresh.base_version;
    old.base_path = fresh.base_path;
    old.base_display_name = fresh.base_display_name;
    old.new_path = fresh.new_path;
    old.new_display_name = fresh.new_display_name;
    old.clear_display_name = fresh.clear_display_name;
    old.new_summary = fresh.new_summary;
    old.new_content = fresh.new_content;
    old.new_rule = fresh.new_rule;
    old.rationale = fresh.rationale;
    old.revision = old
        .revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Proposal revision exhausted"))?;
    old.revised_by = Some(fresh.requested_by);
    old.reviser_agent_id = fresh.requester_agent_id;
    old.revised_at = Some(fresh.created_at);
    old.held_edit = None;
    old.held_edit_by = None;
    Ok((old, revision))
}

pub(super) async fn person_request_result(
    tenant: &str,
    caller: Option<&Caller>,
    (handle, state): (OperationHandle<'_>, &LibraryState),
    space: Option<&str>,
    item: ItemRef<'_>,
) -> Result<PersonRequest, PersonRequestError> {
    person_request_result_mode(
        tenant,
        caller,
        (handle, state),
        (space, item),
        HeldEdits::Hidden,
    )
    .await
}

pub(super) async fn person_request_result_mode(
    tenant: &str,
    caller: Option<&Caller>,
    (handle, state): (OperationHandle<'_>, &LibraryState),
    (space, item): (Option<&str>, ItemRef<'_>),
    held_edits: HeldEdits,
) -> Result<PersonRequest, PersonRequestError> {
    let repository = PersonRequestRepository::builder()
        .token_space(caller.and_then(Caller::token_space))
        .connection(handle.transaction())
        .build();
    let row = match space {
        Some(space) => repository.read(space, item).await?,
        None => match item {
            ItemRef::Id(id) => repository.read_in_tenant(tenant, id).await?,
            ItemRef::Key(_) => None,
        },
    }
    .ok_or(PersonRequestError::NotFound)?;
    let now = super::live_database_now(handle.transaction()).await?;
    project_request_result_mode(tenant, caller, (handle, state), &row, (now, held_edits)).await
}

pub(super) async fn project_request_result(
    tenant: &str,
    caller: Option<&Caller>,
    (handle, state): (OperationHandle<'_>, &LibraryState),
    row: &person_request::Model,
    now: DateTime<Utc>,
) -> Result<PersonRequest, PersonRequestError> {
    project_request_result_mode(
        tenant,
        caller,
        (handle, state),
        row,
        (now, HeldEdits::Hidden),
    )
    .await
}

async fn project_request_result_mode(
    tenant: &str,
    caller: Option<&Caller>,
    (handle, state): (OperationHandle<'_>, &LibraryState),
    row: &person_request::Model,
    (now, held_edits): (DateTime<Utc>, HeldEdits),
) -> Result<PersonRequest, PersonRequestError> {
    let mode = match held_edits {
        HeldEdits::Hidden => RequestProjectionMode::Full,
        HeldEdits::Shown => RequestProjectionMode::FullWithHeldEdits,
    };
    let details = Box::pin(project_requests_at(
        (handle, state),
        tenant,
        caller,
        from_ref(row),
        (mode, now),
    ))
    .await?
    .pop()
    .map(Box::new)
    .ok_or(PersonRequestError::NotFound)?;
    let task = if let Some(task) = row.from_task_id {
        TaskRepository::builder()
            .token_space(caller.and_then(Caller::token_space))
            .connection(handle.transaction())
            .build()
            .by_id(&task.to_string())
            .await?
    } else {
        None
    };
    let decided_by = if let Some(id) = row.decided_by {
        super::people::people_names(handle.transaction(), tenant, &[id.to_string()])
            .await?
            .remove(&id.to_string())
    } else {
        None
    };
    let (decided_by, decided_at) = decided(row, &details, decided_by);
    Ok(PersonRequest {
        details,
        from_task_id: task
            .as_ref()
            .map(|task| encode_task_id(task.random_id).into()),
        from_task_key: task.map(|task| format_key(KeyKind::Task, task.number)),
        decided_by,
        decided_at,
    })
}

/// A request's decider and decision time. A due Not me reads as open before its row says so, so
/// the row's decision then no longer stands, and an expired hold that staled a gate uses the
/// projected timestamp from `details`.
pub(super) fn decided(
    row: &person_request::Model,
    details: &PersonRequestListItem,
    decider: Option<String>,
) -> (Option<String>, Option<i64>) {
    if let Some(resolution) = &details.resolution {
        let at = resolution.resolved_at.0.timestamp_millis();
        return (resolution.by.as_ref().map(|by| by.name.clone()), Some(at));
    }
    if details.status == PersonRequestStatus::Pending {
        return (None, None);
    }
    let withheld = row.cause.is_some() && details.cause.is_none();
    let stale_from_hold = details.status == PersonRequestStatus::Stale && row.status == "resolved";
    // Only the asking agent withdraws its request without a cause; the row records its sponsor.
    let agent = details
        .requester_agent_name
        .clone()
        .filter(|_| row.cause.is_none() && details.status == PersonRequestStatus::Withdrawn);
    let decider = decider.map(|person| agent.unwrap_or(person));
    (
        decider.filter(|_| !withheld && !stale_from_hold),
        details.decided_at.or_else(|| {
            (!stale_from_hold)
                .then_some(row.decided_at)
                .flatten()
                .map(wire_time)
        }),
    )
}

async fn submission_space(
    write: &mut Write<'_>,
    caller: &Caller,
    source: PersonRequestSource<'_>,
) -> Result<(String, Option<space_task::Model>), PersonRequestError> {
    match source {
        PersonRequestSource::Space(key) => {
            let space = lock_request_space(write, caller, key, WRITE_ROLES).await?;
            crate::open_space(write, space.space.id, crate::SpaceEntry::Target(space.role)).await?;
            Ok((space.space.id.to_string(), None))
        }
        PersonRequestSource::Task(target) => {
            let path = if let Some(path) = target.path_space {
                Some(tenant_space(write.transaction(), caller, path).await?.0)
            } else {
                None
            };
            let observed = resolve_task(write.transaction(), caller, path.as_ref(), target.task_id)
                .await?
                .filter(|task| path.as_ref().is_none_or(|space| task.space_id == space.id))
                .ok_or(super::TaskAccessError::NotFound)?;
            lock_request_space(write, caller, &observed.space_id.to_string(), WRITE_ROLES).await?;
            let mut task = check_task(
                write.access(),
                caller,
                target.check(TaskAction::SubmitPersonRequest),
            )
            .await?;
            super::task_leases::renew(write, caller, &mut task).await?;
            Ok((task.space_id.to_string(), Some(task)))
        }
    }
}

pub(super) fn new_parent(
    (tenant, person, agent): (&str, &str, Option<Uuid>),
    (space, link_token): (&str, String),
    task: Option<Uuid>,
    lead: Option<Uuid>,
    now: i64,
) -> Result<person_request::Model, PersonRequestError> {
    Ok(person_request::Model {
        gate: None,
        text_folded: String::new(),
        id: primary_key(),
        tenant_id: require_stored_id(tenant)?,
        space_id: Some(require_stored_id(space)?),
        number: Some(0),
        link_token,
        requested_by: require_stored_id(person)?,
        requester_agent_id: agent,
        reverses_decision: None,
        from_task_id: task,
        open_task_id: task.filter(|_| agent.is_some()),
        goal_id: None,
        opened_by: None,
        opened_at: None,
        opening_id: None,
        waits_on: lead,
        status: "pending".to_owned(),
        kind: "knowledge".to_owned(),
        target_version: 1,
        blocking: false,
        words_removed: false,
        words_removed_notice_pending: false,
        prompt: None,
        why: None,
        meanwhile: None,
        if_no_answer_text: None,
        if_no_answer_at: None,
        options: None,
        values: None,
        details: None,
        decided_channel: None,
        decided_device: None,
        decided_tool: None,
        decision_id: None,
        resolution_decision: None,
        resolution_option_id: None,
        take_option_id: None,
        take_ended_at: None,
        resolution_text: None,
        from_task_deleted: false,
        picked_up_at: None,
        reminded_at: None,
        acknowledged_for: None,
        acknowledged_decision_id: None,
        host_kind: None,
        host_target: None,
        host_target_kind: None,
        host_words: None,
        operation: None,
        arguments: None,
        opened_for_join: false,
        cause: None,
        reason: None,
        reason_code: None,
        reason_values: None,
        decided_by: None,
        decided_at: None,
        created_at: stored_time(now)?,
    })
}

async fn lock_targets(
    transaction: &DatabaseTransaction,
    space: &str,
    contents: &[SubmissionContent],
    settled: &BTreeSet<Uuid>,
) -> Result<Vec<entry::Model>, PersonRequestError> {
    let targets: Vec<_> = contents
        .iter()
        .filter_map(|content| match content {
            SubmissionContent::Request(
                PersonRequestContent::Change { target, .. }
                | PersonRequestContent::Delete { target, .. },
            ) => Some(&target.target),
            SubmissionContent::Request(PersonRequestContent::Create { .. })
            | SubmissionContent::StagedCreate { .. } => None,
        })
        .collect();
    if targets.is_empty() && settled.is_empty() {
        return Ok(Vec::new());
    }
    let mut entries = KnowledgeRepository::builder()
        .connection(transaction)
        .build()
        .lock_targets(space, &targets, settled)
        .await?;
    // A declined create's entry is only locked here: it has no version to propose against.
    entries.retain(|entry| entry.latest_version.is_some());
    Ok(entries)
}

fn proposal_basis(
    content: &SubmissionContent,
    entries: &[entry::Model],
) -> Result<(Option<i64>, Option<String>), PersonRequestError> {
    let basis = match content {
        SubmissionContent::Request(PersonRequestContent::Create { rationale, .. }) => {
            (None, rationale.clone())
        }
        SubmissionContent::StagedCreate { .. } => (None, None),
        SubmissionContent::Request(
            PersonRequestContent::Change {
                target, rationale, ..
            }
            | PersonRequestContent::Delete { target, rationale },
        ) => {
            check_version(&target_entry(&target.target, entries)?, target.version)?;
            (Some(target.version), rationale.clone())
        }
    };
    Ok(basis)
}

async fn proposed_model(
    (transaction, caller, parent): (&DatabaseTransaction, &Caller, &person_request::Model),
    content: SubmissionContent,
    entries: &[entry::Model],
    (rules_limit, tries): (u64, usize),
) -> Result<proposal::Model, PersonRequestError> {
    let (version, rationale) = proposal_basis(&content, entries)?;
    let (action, entry, changes) =
        proposal_content((transaction, tries), parent, content, entries).await?;
    if action == "change" {
        super::knowledge_rules::check_proposal_rules_limit(
            transaction,
            &entry,
            changes.rule,
            changes.content.as_deref(),
            rules_limit,
        )
        .await?;
    }
    let (new_display_name, clear_display_name) = proposal_display_name(changes.display_name);
    Ok(proposal::Model {
        id: primary_key(),
        erased_by: None,
        erased_at: None,
        tenant_id: parent.tenant_id,
        space_id: parent_space(parent)?,
        request_id: parent.id,
        action: action.to_owned(),
        knowledge_id: entry.id,
        base_version: version,
        rationale,
        base_path: (action != "create").then_some(entry.path),
        base_display_name: (action != "create").then_some(entry.display_name).flatten(),
        new_display_name,
        clear_display_name,
        revision: 1,
        reviser_agent_id: None,
        revised_by: None,
        revised_at: None,
        new_path: changes.path,
        new_summary: changes.summary,
        text_folded: String::new(),
        new_content: changes.content,
        new_rule: changes.rule,
        attached_file_ids: super::knowledge_files::stored_file_ids(&changes.files.attach),
        removed_file_ids: super::knowledge_files::stored_file_ids(&changes.files.remove),
        requested_by: require_stored_id(&caller.person_id)?,
        requester_agent_id: caller.agent_id(),
        status: "pending".to_owned(),
        decided_by: None,
        decided_channel: None,
        decided_device: None,
        decided_tool: None,
        decided_at: None,
        edited: false,
        held_edit: None,
        held_edit_by: None,
        reject_reason: None,
        decline_reason: None,
        decline_duplicate_of: None,
        decision_id: None,
        created_at: stored_time(now_millis()?)?,
    })
}

fn target_entry(
    target: &super::KnowledgeTarget,
    entries: &[entry::Model],
) -> Result<entry::Model, PersonRequestError> {
    entries
        .iter()
        .find(|entry| {
            target
                .path
                .as_ref()
                .is_some_and(|name| entry.path_key.as_ref() == Some(&name.to_lowercase()))
                || target.key.as_ref().is_some_and(|key| {
                    *key == entry.id.to_string()
                        || *key == format_key(KeyKind::Knowledge, entry.number)
                })
        })
        .cloned()
        .ok_or(KnowledgeError::NotFound.into())
}

fn call_target(source: PersonRequestSource<'_>) -> CallTarget<'_> {
    match source {
        PersonRequestSource::Space(space) => CallTarget::Space(space),
        PersonRequestSource::Task(target) => target.into(),
    }
}

pub(in crate::domain) async fn request_in_space(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
) -> Result<(PersonRequest, SpaceIdentity), PersonRequestError> {
    request_in_space_mode((handle, state), caller, space, item, HeldEdits::Hidden).await
}

async fn request_in_space_mode(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
    held_edits: HeldEdits,
) -> Result<(PersonRequest, SpaceIdentity), PersonRequestError> {
    if super::request_reads::conceals_request_details(state, handle.transaction(), caller)
        .await
        .map_err(super::agent_waiting_list::audience_refusal)?
    {
        check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    }
    let (observed, _) = tenant_space(handle.transaction(), caller, space).await?;
    let row = PersonRequestRepository::builder()
        .token_space(caller.token_space())
        .connection(handle.transaction())
        .build()
        .read(&observed.id.to_string(), item)
        .await?
        .ok_or(PersonRequestError::NotFound)?;
    let assigned = !caller.is_agent()
        && row.kind == "agent_join"
        && row.status == "pending"
        && AgentApprovalRepository::builder()
            .connection(handle.transaction())
            .build()
            .in_request(row.id)
            .await?
            .iter()
            .any(|approval| {
                approval.person_id.to_string() == caller.person_id() && approval.state == "pending"
            });
    if assigned {
        super::space_access::check_active_person(handle, caller).await?;
        let request = person_request_result_mode(
            &caller.tenant_id,
            Some(caller),
            (handle, state),
            (Some(&observed.id.to_string()), item),
            held_edits,
        )
        .await?;
        let space = request
            .details
            .space
            .clone()
            .ok_or(PersonRequestError::NotFound)?;
        return Ok((request, space));
    }
    let access = OperationAccess::Read(handle);
    let space = check_space(access, caller, space, READ_ROLES).await?;
    let request = person_request_result_mode(
        &caller.tenant_id,
        Some(caller),
        (handle, state),
        (Some(&space.space.id.to_string()), item),
        held_edits,
    )
    .await?;
    Ok((request, space.identity(handle).await?))
}

// A call by request ID names no space, so a space the caller can't see answers as an unknown request.
pub(super) fn unknown_request(error: PersonRequestError) -> PersonRequestError {
    match error {
        PersonRequestError::Access(SpaceAccessError::NotFound) => PersonRequestError::NotFound,
        error => error,
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct PreparedBatch {
    pub parent: person_request::Model,
    pub proposals: Vec<proposal::Model>,
    #[builder(default = Vec::new())]
    pub replaced: Vec<proposal::Model>,
    #[builder(default = Vec::new())]
    pub revisions: Vec<proposal_revision::Model>,
    pub removed: Vec<String>,
    pub opened: bool,
    pub rule_change: bool,
}

async fn proposal_content(
    (transaction, tries): (&DatabaseTransaction, usize),
    parent: &person_request::Model,
    content: SubmissionContent,
    entries: &[entry::Model],
) -> Result<(&'static str, entry::Model, super::KnowledgeChanges), PersonRequestError> {
    match content {
        SubmissionContent::StagedCreate { entry, changes } => {
            let mut model = (*entry).into_active_model();
            model.deleted_at = Set(None);
            model.updated_at = Set(stored_time(now_millis()?)?);
            let entry = KnowledgeRepository::builder()
                .connection(transaction)
                .build()
                .update(model)
                .await?;
            Ok(("create", entry, changes))
        }
        SubmissionContent::Request(PersonRequestContent::Create { entry: input, .. }) => {
            create_proposal_content((transaction, tries), parent, input).await
        }
        SubmissionContent::Request(PersonRequestContent::Change {
            target,
            mut changes,
            ..
        }) => {
            let entry = target_entry(&target.target, entries)?;
            super::knowledge_files::resolve_kept_files(transaction, &entry, &mut changes).await?;
            Ok(("change", entry, changes))
        }
        SubmissionContent::Request(PersonRequestContent::Delete { target, .. }) => Ok((
            "delete",
            target_entry(&target.target, entries)?,
            super::KnowledgeChanges {
                path: None,
                display_name: super::DisplayNameChange::Keep,
                summary: None,
                content: None,
                rule: None,
                files: Default::default(),
            },
        )),
    }
}

async fn create_proposal_content(
    (transaction, tries): (&DatabaseTransaction, usize),
    parent: &person_request::Model,
    input: super::NewKnowledgeEntry,
) -> Result<(&'static str, entry::Model, super::KnowledgeChanges), PersonRequestError> {
    let space_id = parent_space(parent)?;
    ensure_path_available(transaction, &space_id.to_string(), &input.path, None).await?;
    let derived = stored_derived_display_name(
        &input.path,
        input.display_name.as_deref(),
        Some(&input.content),
    );
    let entry = insert_entry(
        (transaction, tries),
        (parent.tenant_id, &space_id.to_string()),
        &input.path,
        (input.display_name.clone(), derived),
        (None, false),
    )
    .await?;
    let changes = super::KnowledgeChanges::new(
        Some(input.path),
        input.display_name.map_or(
            super::DisplayNameChange::Keep,
            super::DisplayNameChange::Set,
        ),
        Some(input.summary),
        Some(input.content),
        None,
    )?;
    Ok(("create", entry, changes))
}

fn proposal_display_name(change: super::DisplayNameChange) -> (Option<String>, bool) {
    match change {
        super::DisplayNameChange::Keep => (None, false),
        super::DisplayNameChange::Clear => (None, true),
        super::DisplayNameChange::Set(name) => (Some(name), false),
    }
}
