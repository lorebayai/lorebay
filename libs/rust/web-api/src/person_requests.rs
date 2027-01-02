use lorebay_core as core_messages;
use lorebay_core::RequestSizes;
use lorebay_http::WriteOutcome;
use lorebay_http::apply_body_limit;
use std::collections::BTreeMap;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::DateTime;
use lorebay_core::{
    ActorChannel, AgentAdmission, AgentIdentity, AgentWaitingRequestsPage, AppliedKnowledgeVersion,
    ApprovalEdit, ApprovePersonRequestOutcome, BatchViewedCount, CallTarget, Caller, CallerError,
    KnowledgeBatchApproval, KnowledgeBatchLeftOut, LibrarySettings, LibraryState, OnceOutcome,
    ProposalEditState, ProposalRelay, RequestDecision, RequestHold, RequestRead, RequestReceipts,
    RequestResolution, RequestStepUp, RequestWords, SpaceError, StepUpWait, ViewKnowledgeResult,
    WriteCall, WriteOperation, Written, approval_words, approve_knowledge_batch,
    approve_person_request_with_edit, authorize_repeat, list_agent_waiting_requests,
    present_person_request, read_knowledge_batch_approval_run, read_request_step_up,
    read_viewed_knowledge, record_step_up_opener, view_knowledge, write_once, write_once_or_refuse,
    write_once_or_release_or_refuse,
};
use lorebay_core::{
    DeclineReason, DuplicateEntryRef, InboxOrder, InboxPlace, InboxRequestFilters,
    InboxRequestsPage, KnowledgeChanges, KnowledgeProposal, KnowledgeProposalErasure,
    KnowledgeTarget, NewKnowledgeEntry, PersonRequest, PersonRequestAction, PersonRequestContent,
    PersonRequestEntry, PersonRequestError, PersonRequestFilters, PersonRequestListItem,
    PersonRequestPerson, PersonRequestRejection, PersonRequestRevision, PersonRequestSource,
    PersonRequestStatus, PersonRequestTarget, PersonRequestWrite, ProposalRevisionsTarget,
    RequestAcknowledgement, RequestAsker, RequestAssignment, RequestFold, RequestHandOff,
    RequestHandOffKind, RequestHeldUp, RequestRevision, RequestState, RequestTaskRef,
    RevisedPersonRequest, SubmittedPersonRequest, TaskTarget, VersionedKnowledgeTarget,
    WaitingRequestFilters, WaitingRequestOrder, WaitingRequestView, WaitingRequestsPage,
    decode_task_id, list_inbox_requests, list_request_reads, list_request_revisions,
    list_waiting_requests, prepare_person_request_withdrawal, read_person_request,
    read_person_request_after_withdrawal, read_person_request_by_proposal_id,
    read_person_request_in_namespace, read_space, read_submitted_person_requests, read_task,
    record_pickup_if_needed, record_proposal_views_if_needed, record_request_opening_if_needed,
    reject_person_request, revise_person_request, rule_words, submit_person_requests,
    withdraw_person_request,
};
use lorebay_core::{RelayedDecisionsPage, list_relayed_decisions};
use lorebay_http::{ApiTime, IdempotencyError, Page, PageQuery, present};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_messages::{Value, message};
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller, RecoveryCaller, opening_id};
use crate::idempotency::{keep_refusal, keyed_write, recorded_refusal_status, resolve_write_space};
use crate::knowledge::{ApiUpToDateOutcome, KnowledgeProposalEntryFileResponse, method_refusal};
use crate::messages;
use crate::pagination::{api_page, page_options};
use crate::problems::{ApiProblem, REQUEST_RELAY_NOT_ALLOWED};
use crate::spaces::SpacePath;
use crate::tasks::TaskSpaceResponse;
use crate::times::{api_time, optional_time};
use crate::{WebApiState, person_requests_actions};

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ProposalRequest {
    action: String,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    version: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    rationale: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    target_path: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    target_key: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    path: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    content: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    rule: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct SubmitRequest {
    proposals: Vec<ProposalRequest>,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<String>, nullable = false)]
    task_id: Option<Secret<String>>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestPath {
    space: String,
    request: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct WithdrawRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    proposal: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum WithdrawResponse {
    Full {
        #[serde(flatten)]
        request: Box<PersonRequestResponse>,
        #[schema(example = "done")]
        outcome: WriteOutcome,
        #[serde(skip_serializing_if = "Option::is_none")]
        notice: Option<String>,
    },
    // The receipt's fixed field count keeps the OpenAPI forms disjoint.
    #[schema(max_properties = 3)]
    Notice {
        outcome: WriteOutcome,
        say: String,
        address: String,
    },
}

/// A proposal UUID.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ProposalPath {
    space: String,
    proposal: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OpeningQuery {
    /// The opening's UUIDv7, which the web sends once the request is on screen.
    opening: Option<String>,
    /// Include the current reader's authorized source task title for Inbox focus.
    inbox: Option<bool>,
}

impl OpeningQuery {
    fn detail_view(&self) -> RequestDetailView {
        match self.inbox {
            Some(true) => RequestDetailView::Inbox,
            _ => RequestDetailView::Standard,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RequestDetailView {
    Inbox,
    Standard,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RevisionsQuery {
    #[param(required = true)]
    proposal_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestRevisionResponse {
    request_id: String,
    #[schema(required = true)]
    short_link: Option<String>,
    proposal_id: String,
    revision: i64,
    current: bool,
    author: PersonRequestPerson,
    #[schema(required = true)]
    agent: Option<AgentIdentity>,
    at: ApiTime,
    remove: bool,
    #[schema(required = true)]
    rule: Option<bool>,
    #[schema(required = true)]
    path: Option<String>,
    #[schema(required = true)]
    name: Option<String>,
    clear_name: bool,
    #[schema(required = true)]
    summary: Option<String>,
    #[schema(required = true)]
    content: Option<String>,
    #[schema(required = true)]
    rationale: Option<String>,
    #[schema(required = true)]
    base_version: Option<i64>,
    #[schema(required = true)]
    base_path: Option<String>,
    #[schema(required = true)]
    base_name: Option<String>,
}

impl TryFrom<RequestRevision> for RequestRevisionResponse {
    type Error = ApiProblem;

    fn try_from(revision: RequestRevision) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .request_id(revision.request_id)
            .short_link(revision.short_link)
            .proposal_id(revision.proposal_id)
            .revision(revision.revision)
            .current(revision.current)
            .author(revision.author)
            .agent(revision.agent)
            .at(api_time(revision.at)?)
            .remove(revision.remove)
            .rule(revision.rule)
            .path(revision.path)
            .name(revision.name)
            .clear_name(revision.clear_name)
            .summary(revision.summary)
            .content(revision.content)
            .rationale(revision.rationale)
            .base_version(revision.base_version)
            .base_path(revision.base_path)
            .base_name(revision.base_name)
            .build())
    }
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RejectRequest {
    #[serde(default)]
    quote: Option<String>,
    #[serde(default)]
    #[schema(required = true)]
    hash: String,
    #[serde(default, deserialize_with = "present")]
    #[schema(value_type = Option<DeclineReason>, nullable = false)]
    reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    duplicate_of: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    text: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct EditRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    path: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    content: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[schema(as = KnowledgeProposalDecisionRequest)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DecisionRequest {
    /// Proposal content hash from the request read; required unless `all` is true.
    #[serde(default)]
    #[schema(nullable = false)]
    hash: Option<String>,
    /// The person's exact words, when their agent relays the approval; cannot be combined with `all`.
    #[serde(default)]
    #[builder(default = None)]
    quote: Option<String>,
    /// Optional edits to apply on approval; cannot be combined with `all`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    edit: Option<EditRequest>,
    /// Set true to approve every eligible viewed proposal in the batch at once (excludes `hash`, `edit`, and `quote`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    #[schema(nullable = false)]
    all: Option<bool>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviseRequest {
    #[serde(default)]
    proposal_id: String,
    #[serde(flatten)]
    goal: lorebay_core::ProposedGoalFields,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    path: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<Option<String>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    summary: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    content: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    rule: Option<bool>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    rationale: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiPersonRequestAction {
    Change,
    Create,
    Delete,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiPersonRequestStatus {
    Approved,
    Dismissed,
    Pending,
    Rejected,
    Resolved,
    Stale,
    Withdrawn,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestEntryResponse {
    kind: String,
    id: String,
    #[schema(required = true)]
    key: Option<String>,
    #[schema(required = true)]
    short_link: Option<String>,
    #[serde(skip_serializing_if = "String::is_empty")]
    path: String,
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    title_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    title_values: Option<serde_json::Map<String, serde_json::Value>>,
    #[schema(required = true)]
    version: Option<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestAssignmentResponse {
    #[schema(required = true)]
    from: Option<PersonRequestPerson>,
    #[schema(required = true)]
    to: Option<PersonRequestPerson>,
    #[schema(required = true)]
    by: Option<PersonRequestPerson>,
    cause: String,
    #[schema(required = true)]
    reason: Option<String>,
    at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestHandOffResponse {
    kind: RequestHandOffKind,
    #[schema(required = true)]
    from: Option<PersonRequestPerson>,
    #[schema(required = true)]
    to: Option<PersonRequestPerson>,
    #[schema(required = true)]
    by: Option<PersonRequestPerson>,
    reason: String,
    #[schema(required = true)]
    reason_code: Option<String>,
    #[schema(required = true)]
    reason_values: Option<serde_json::Value>,
    at: ApiTime,
    #[schema(required = true)]
    not_me: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "each flag is an independent field of the answer"
)]
pub(crate) struct KnowledgeProposalResponse {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    relayed: Option<ProposalRelay>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    channel: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    channel_code: Option<String>,
    #[builder(default = serde_json::Map::new())]
    #[serde(skip_serializing_if = "serde_json::Map::is_empty")]
    channel_values: serde_json::Map<String, serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    erased: Option<KnowledgeProposalErasure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    taken_back_by: Option<String>,
    id: String,
    action: ApiPersonRequestAction,
    status: ApiPersonRequestStatus,
    target: PersonRequestEntryResponse,
    revision: i64,
    hash: String,
    requested_by: String,
    #[schema(required = true)]
    requester_agent_id: Option<String>,
    requester_agent_name: Option<String>,
    #[schema(required = true)]
    reviser_agent_id: Option<String>,
    reviser_agent_name: Option<String>,
    #[schema(required = true)]
    revised_by: Option<String>,
    #[schema(required = true)]
    revised_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outdated: Option<bool>,
    #[schema(required = true)]
    new_name: Option<String>,
    proposed_title: String,
    clear_name: bool,
    #[schema(required = true)]
    new_path: Option<String>,
    #[schema(required = true)]
    new_summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    new_content: Option<String>,
    rule_change: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    viewed: Option<bool>,
    #[schema(required = true)]
    new_rule: Option<bool>,
    #[schema(required = true)]
    base_version: Option<i64>,
    #[schema(required = true)]
    rationale: Option<String>,
    #[schema(required = true)]
    base_name: Option<String>,
    base_name_explicit: bool,
    #[schema(required = true)]
    base_path: Option<String>,
    #[schema(required = true)]
    decided_by: Option<String>,
    /// Present only when the decider has left or was removed from the tenant.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    decided_by_former: bool,
    #[schema(required = true)]
    decided_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    approval_mark: Option<String>,
    #[serde(skip_serializing_if = "ProposalEditState::is_unchanged")]
    #[schema(value_type = bool)]
    edited: ProposalEditState,
    #[schema(required = true)]
    reject_reason: Option<String>,
    #[schema(required = true)]
    decline_reason: Option<DeclineReason>,
    #[schema(required = true)]
    decline_duplicate_of: Option<DuplicateEntryRef>,
    decisions: Vec<RequestDecision>,
    created_at: ApiTime,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    attached: Vec<KnowledgeProposalEntryFileResponse>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<KnowledgeProposalEntryFileResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentJoinResponse {
    agent_id: String,
    space_id: String,
    state: String,
    request: Option<String>,
    waiting_on: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestListItemResponse {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    taken_back_decisions: Vec<lorebay_core::TakenBackRequestDecision>,
    cause: Option<String>,
    reason: Option<String>,
    #[schema(required = true)]
    reason_code: Option<String>,
    #[schema(required = true)]
    reason_values: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_join: Option<AgentJoinResponse>,
    decisions: Vec<RequestDecision>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    deciders: Option<Vec<PersonRequestPerson>>,
    #[schema(required = true)]
    words: Option<RequestWords>,
    /// Present only when the operator erased a Question's prompt or option label.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    words_removed: bool,
    #[schema(required = true)]
    already_holds: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    already_holds_code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    already_holds_values: Option<serde_json::Map<String, serde_json::Value>>,
    #[schema(required = true)]
    resolution: Option<RequestResolution>,
    #[schema(required = true)]
    receipts: Option<RequestReceipts>,
    #[schema(required = true)]
    hold: Option<RequestHold>,
    kind: String,
    verb: String,
    #[schema(required = true)]
    space: Option<TaskSpaceResponse>,
    blocking: bool,
    holds_up: Vec<RequestHeldUp>,
    #[schema(required = true)]
    due: Option<ApiTime>,
    #[schema(required = true)]
    acknowledged: Option<RequestAcknowledgement>,
    hand_offs: Vec<RequestHandOffResponse>,
    #[schema(required = true)]
    held_space_detail: Option<String>,
    #[schema(required = true)]
    fold: Option<RequestFold>,
    #[schema(required = true)]
    agent_open_count: Option<i64>,
    #[schema(required = true)]
    task: Option<RequestTaskResponse>,
    #[schema(value_type = Option<String>, format = "uuid", required = true)]
    check_id: Option<Uuid>,
    id: String,
    #[schema(required = true)]
    key: Option<String>,
    #[schema(required = true)]
    short_link: Option<String>,
    status: ApiPersonRequestStatus,
    state: RequestState,
    asker: RequestAsker,
    asked_at: ApiTime,
    requested_by: String,
    #[schema(required = true)]
    requester_agent_id: Option<String>,
    requester_agent_name: Option<String>,
    #[schema(required = true)]
    waits_on: Option<PersonRequestPerson>,
    #[schema(required = true)]
    target: Option<PersonRequestEntryResponse>,
    proposals: Vec<KnowledgeProposalResponse>,
    assignments: Vec<RequestAssignmentResponse>,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PersonRequestResponse {
    #[serde(flatten)]
    details: PersonRequestListItemResponse,
    #[schema(required = true)]
    from_task_key: Option<String>,
    #[schema(required = true)]
    decided_by: Option<String>,
    #[schema(required = true)]
    decided_at: Option<ApiTime>,
}
/// One request as it is read, saying where the reader's waiting Approval is clicked or why a Rule
/// change in it can't be approved.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReadRequestResponse {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    say: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    step_up: Option<RequestStepUp>,
    #[serde(flatten)]
    request: PersonRequestResponse,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum ControlWaitingResponse {
    Full(WaitingApprovalResponse),
    #[schema(max_properties = 3)]
    Notice {
        outcome: WriteOutcome,
        say: String,
        address: String,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingApprovalResponse {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    interval: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    review: Option<Box<lorebay_core::EditReview>>,
    outcome: WriteOutcome,
    waiting_on: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    request_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proposal_id: Option<String>,
    #[schema(required = true)]
    short_link: Option<String>,
    detail: String,
    /// Where the person approves, when only their click in a browser is missing.
    #[serde(skip_serializing_if = "Option::is_none")]
    destination: Option<String>,
    /// The Approval an agent's ask for a control operation raised.
    #[serde(skip_serializing_if = "Option::is_none")]
    request: Option<Box<PersonRequestResponse>>,
    /// True when only a click in the person's browser can decide after Not me (no step-up hand-off).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    needs_click: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

impl WaitingApprovalResponse {
    /// Marks a waiting response that requires a direct browser click after Not me.
    pub(crate) fn needs_click(wait: StepUpWait) -> Self {
        Self {
            needs_click: true,
            ..wait.into()
        }
    }

    /// Answers an agent's ask for a change that waits for its person's approval.
    pub(crate) fn raised(
        wait: StepUpWait,
        request: PersonRequestResponse,
        removed: Vec<String>,
    ) -> Self {
        Self {
            request: Some(Box::new(request)),
            removed,
            ..wait.into()
        }
    }
}

impl From<StepUpWait> for WaitingApprovalResponse {
    fn from(wait: StepUpWait) -> Self {
        Self {
            interval: wait
                .destination
                .is_some()
                .then_some(lorebay_core::APPROVAL_POLL_INTERVAL_SECONDS),
            outcome: WriteOutcome::Waiting,
            review: wait.review,
            waiting_on: wait.waiting_on,
            request_id: wait.request_id,
            proposal_id: wait.proposal_id,
            short_link: wait.short_link,
            detail: wait.detail.english(),
            destination: wait.destination,
            request: None,
            needs_click: false,
            removed: wait.removed,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum SubmittedResponse {
    Full {
        #[serde(skip_serializing_if = "Option::is_none")]
        say: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        address: Option<String>,
        #[serde(flatten)]
        request: Box<PersonRequestResponse>,
        proposal_ids: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        task_title: Option<String>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        removed: Vec<String>,
    },
    // The receipt's fixed field count keeps the OpenAPI forms disjoint.
    #[schema(max_properties = 3)]
    Notice {
        say: String,
        address: String,
        proposal_ids: Vec<String>,
    },
}
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SubmittedBatchResponse {
    outcome: WriteOutcome,
    requests: Vec<SubmittedResponse>,
}

impl SubmittedBatchResponse {
    pub(crate) fn from_submitted<R: Into<RequestRead<PersonRequest>>>(
        submitted: Vec<SubmittedPersonRequest<R>>,
    ) -> Result<Self, ApiProblem> {
        Ok(Self {
            outcome: WriteOutcome::Done,
            requests: submitted
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
        })
    }
}
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum RevisedResponse {
    Full {
        outcome: WriteOutcome,
        #[serde(flatten)]
        request: Box<PersonRequestResponse>,
        #[serde(skip_serializing_if = "String::is_empty")]
        proposal_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        was_outdated: Option<bool>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        removed: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        say: Option<String>,
    },
    // The receipt's fixed field count keeps the OpenAPI forms disjoint.
    #[schema(max_properties = 4)]
    Notice {
        outcome: WriteOutcome,
        say: String,
        address: String,
        #[serde(skip_serializing_if = "String::is_empty")]
        proposal_id: String,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RequestTaskResponse {
    task_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    title: Option<String>,
}

impl RequestTaskResponse {
    fn for_source(task: RequestTaskRef, title: Option<String>) -> Self {
        Self {
            task_id: task.task_id,
            key: task.key,
            short_link: task.short_link,
            state: task.state,
            title,
        }
    }
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceRequestsQuery {
    /// Defaults to `all`. People and their own agents can read `relayed`.
    view: Option<String>,
    /// Only available in the `all` view.
    status: Option<String>,
    /// In the `all` view, finds requests by their own words: a question, its options
    /// and its why; what an approval is for and its values; a result's headline; a goal's
    /// checks and evidence; or a proposal's path, name, summary or target name. Case and
    /// accents don't count. Does not search the title of the task or goal, or an agent's
    /// request to join.
    keyword: Option<String>,
    /// Only available in the `relayed` view.
    agent: Option<String>,
    /// Only available in the `relayed` view.
    kind: Option<String>,
    #[param(ignore)]
    space: Option<String>,
    #[param(ignore)]
    order: Option<String>,
    #[param(ignore)]
    after: Option<String>,
    #[param(ignore)]
    as_of: Option<String>,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingQuery {
    /// People and their own agents can read relayed decisions.
    view: Option<String>,
    space: Option<String>,
    kind: Option<String>,
    agent: Option<String>,
    order: Option<String>,
    after: Option<String>,
    as_of: Option<String>,
    #[param(ignore)]
    status: Option<String>,
    #[param(ignore)]
    keyword: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceRequestPath {
    request: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingVerbResponse {
    answer: u64,
    approve: u64,
    review: u64,
    decide: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingHeadResponse {
    total: u64,
    blocking: u64,
    #[schema(required = true)]
    oldest_asked_at: Option<ApiTime>,
    by_verb: WaitingVerbResponse,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResolvedWaitingResponse {
    #[serde(flatten)]
    request: PersonRequestListItemResponse,
    #[schema(required = true)]
    decided_by: Option<String>,
    decided_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct WaitingResponse {
    server_time: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    head: Option<WaitingHeadResponse>,
    items: Vec<PersonRequestListItemResponse>,
    #[schema(required = true)]
    next_cursor: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    also_decide: Option<Vec<PersonRequestListItemResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    also_decide_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    resolved: Option<Vec<ResolvedWaitingResponse>>,
    /// All matching requests resolved since local midnight, including those beyond the preview.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    resolved_today_count: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    counts: Option<BTreeMap<String, u64>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxResponse {
    as_of: ApiTime,
    items: Vec<InboxItemResponse>,
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct InboxItemResponse {
    #[serde(flatten)]
    request: PersonRequestListItemResponse,
    position: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    shown_at: Option<ApiTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    decided_at: Option<ApiTime>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentWaitingResponse {
    server_time: ApiTime,
    text: String,
    items: Vec<WaitingItemResponse>,
    #[schema(required = true)]
    next_cursor: Option<String>,
    elsewhere: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct WaitingItemResponse {
    request_id: String,
    address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    request: Option<PersonRequestListItemResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum NamespaceWaitingResponse {
    Agent(AgentWaitingResponse),
    Inbox(InboxResponse),
    Person(WaitingResponse),
    Relayed(RelayedDecisionsPage),
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum SpaceRequestsResponse {
    // Distinct fields disambiguate the two response shapes when both item arrays are empty.
    #[schema(max_properties = 2)]
    All {
        items: Vec<RequestRead<PersonRequestListItemResponse>>,
        #[schema(required = true)]
        next_cursor: Option<String>,
    },
    Relayed(RelayedDecisionsPage),
}

impl WaitingQuery {
    fn relayed_filters(self) -> Result<WaitingRequestFilters, ApiProblem> {
        refuse_fields(&[
            ("order", &self.order),
            ("after", &self.after),
            ("as_of", &self.as_of),
            ("status", &self.status),
            ("keyword", &self.keyword),
        ])?;
        Ok(WaitingRequestFilters {
            space: self.space,
            agent: self.agent,
            kind: self.kind,
            ..Default::default()
        })
    }
}

impl TryFrom<AgentWaitingRequestsPage> for AgentWaitingResponse {
    type Error = ApiProblem;

    fn try_from(page: AgentWaitingRequestsPage) -> Result<Self, Self::Error> {
        Ok(Self {
            server_time: api_time(page.server_time)?,
            text: page.text,
            items: page
                .items
                .into_iter()
                .map(|item| {
                    Ok(WaitingItemResponse {
                        request_id: item.request_id,
                        address: item.address,
                        request: item.request.map(TryInto::try_into).transpose()?,
                    })
                })
                .collect::<Result<_, ApiProblem>>()?,
            next_cursor: page.next_cursor,
            elsewhere: page.elsewhere,
        })
    }
}

impl From<PersonRequestAction> for ApiPersonRequestAction {
    fn from(action: PersonRequestAction) -> Self {
        match action {
            PersonRequestAction::Change => Self::Change,
            PersonRequestAction::Create => Self::Create,
            PersonRequestAction::Delete => Self::Delete,
        }
    }
}

impl From<PersonRequestStatus> for ApiPersonRequestStatus {
    fn from(status: PersonRequestStatus) -> Self {
        match status {
            PersonRequestStatus::Approved => Self::Approved,
            PersonRequestStatus::Dismissed => Self::Dismissed,
            PersonRequestStatus::Pending => Self::Pending,
            PersonRequestStatus::Rejected => Self::Rejected,
            PersonRequestStatus::Resolved => Self::Resolved,
            PersonRequestStatus::Stale => Self::Stale,
            PersonRequestStatus::Withdrawn => Self::Withdrawn,
        }
    }
}

impl From<PersonRequestEntry> for PersonRequestEntryResponse {
    fn from(entry: PersonRequestEntry) -> Self {
        Self {
            kind: entry.kind,
            id: entry.id,
            key: entry.key,
            short_link: entry.short_link,
            path: entry.path,
            title: entry.title,
            title_code: entry.title_code,
            title_values: entry.title_values,
            version: entry.version,
        }
    }
}
impl TryFrom<RequestHandOff> for RequestHandOffResponse {
    type Error = ApiProblem;
    fn try_from(hand_off: RequestHandOff) -> Result<Self, Self::Error> {
        Ok(Self {
            kind: hand_off.kind,
            from: hand_off.from,
            to: hand_off.to,
            by: hand_off.by,
            reason: hand_off.reason,
            reason_code: hand_off.reason_code,
            reason_values: hand_off.reason_values,
            at: api_time(hand_off.at)?,
            not_me: hand_off.not_me,
        })
    }
}

impl TryFrom<RequestAssignment> for RequestAssignmentResponse {
    type Error = ApiProblem;
    fn try_from(assignment: RequestAssignment) -> Result<Self, Self::Error> {
        Ok(Self {
            from: assignment.from,
            to: assignment.to,
            by: assignment.by,
            cause: assignment.cause,
            reason: assignment.reason,
            at: api_time(assignment.at)?,
        })
    }
}
impl TryFrom<KnowledgeProposal> for KnowledgeProposalResponse {
    type Error = ApiProblem;
    fn try_from(proposal: KnowledgeProposal) -> Result<Self, Self::Error> {
        Ok(Self {
            erased: proposal.erased,
            relayed: proposal.relayed,
            channel: proposal.channel,
            channel_code: proposal.channel_code,
            channel_values: proposal.channel_values,
            id: proposal.id,
            action: proposal.action.into(),
            status: proposal.status.into(),
            target: proposal.target.into(),
            revision: proposal.revision,
            hash: proposal.hash,
            requested_by: proposal.requested_by,
            requester_agent_id: proposal.requester_agent_id,
            requester_agent_name: proposal.requester_agent_name,
            reviser_agent_id: proposal.reviser_agent_id,
            reviser_agent_name: proposal.reviser_agent_name,
            revised_by: proposal.revised_by,
            revised_at: optional_time(proposal.revised_at)?,
            outdated: proposal.outdated,
            new_name: proposal.new_name,
            proposed_title: proposal.proposed_title,
            clear_name: proposal.clear_name,
            new_path: proposal.new_path,
            new_summary: proposal.new_summary,
            new_content: proposal.new_content,
            rule_change: proposal.rule_change,
            viewed: proposal.viewed,
            new_rule: proposal.new_rule,
            base_version: proposal.base_version,
            rationale: proposal.rationale,
            base_name: proposal.base_name,
            base_name_explicit: proposal.base_name_explicit,
            base_path: proposal.base_path,
            decided_by: proposal.decided_by,
            decided_by_former: proposal.decided_by_former,
            decided_at: optional_time(proposal.decided_at)?,
            approval_mark: proposal.approval_mark,
            taken_back_by: proposal.taken_back_by,
            edited: proposal.edited,
            reject_reason: proposal.reject_reason,
            decline_reason: proposal.decline_reason,
            decline_duplicate_of: proposal.decline_duplicate_of,
            decisions: proposal.decisions,
            created_at: api_time(proposal.created_at)?,
            attached: proposal.attached.into_iter().map(Into::into).collect(),
            removed: proposal.removed.into_iter().map(Into::into).collect(),
        })
    }
}

impl TryFrom<ProposalRequest> for PersonRequestContent {
    type Error = ApiProblem;

    fn try_from(value: ProposalRequest) -> Result<Self, Self::Error> {
        Ok(match value.action.as_str() {
            "create" => return create_proposal(value),
            "change" => Self::Change {
                target: VersionedKnowledgeTarget::new(
                    KnowledgeTarget::new(value.target_path, value.target_key)?,
                    required_version(value.version)?,
                )?,
                changes: KnowledgeChanges::new(
                    value.path,
                    value.name.into(),
                    value.summary,
                    value.content,
                    value.rule,
                )?,
                rationale: value.rationale,
            },
            "delete" => {
                if value.name.is_some() {
                    return Err(not_accepted("name"));
                }
                if value.rule.is_some() {
                    return Err(not_accepted("rule"));
                }
                refuse_fields(&[
                    ("path", &value.path),
                    ("summary", &value.summary),
                    ("content", &value.content),
                ])?;
                Self::Delete {
                    target: VersionedKnowledgeTarget::new(
                        KnowledgeTarget::new(value.target_path, value.target_key)?,
                        required_version(value.version)?,
                    )?,
                    rationale: value.rationale,
                }
            }
            _ => {
                return Err(ApiProblem::invalid(
                    "action",
                    "invalid",
                    message!(messages, "web-api-validation-failed-proposal-action"),
                ));
            }
        })
    }
}

fn create_proposal(value: ProposalRequest) -> Result<PersonRequestContent, ApiProblem> {
    refuse_fields(&[
        ("target_path", &value.target_path),
        ("target_key", &value.target_key),
    ])?;
    if value.rule.is_some() {
        return Err(not_accepted("rule"));
    }
    if value.version.is_some() {
        return Err(not_accepted("version"));
    }
    Ok(PersonRequestContent::Create {
        entry: NewKnowledgeEntry::new(
            required("path", value.path)?,
            value.name.flatten(),
            required("summary", value.summary)?,
            required("content", value.content)?,
        )?,
        rationale: value.rationale,
    })
}

impl TryFrom<SpaceRequestsQuery> for PersonRequestFilters {
    type Error = ApiProblem;

    fn try_from(query: SpaceRequestsQuery) -> Result<Self, Self::Error> {
        refuse_fields(&[("agent", &query.agent), ("kind", &query.kind)])?;
        let status = query
            .status
            .as_deref()
            .map(|status| match status {
                "pending" => Ok(PersonRequestStatus::Pending),
                "resolved" => Ok(PersonRequestStatus::Resolved),
                "withdrawn" => Ok(PersonRequestStatus::Withdrawn),
                "stale" => Ok(PersonRequestStatus::Stale),
                _ => Err(()),
            })
            .transpose()
            .map_err(|_| {
                let detail = message!(messages, "web-api-validation-failed-request-status");
                ApiProblem::invalid("status", "invalid", detail)
            })?;
        Ok(Self::new(status, query.keyword)?)
    }
}

fn agent_join_response(join: AgentAdmission) -> AgentJoinResponse {
    AgentJoinResponse {
        agent_id: join.agent_id,
        space_id: join.space_id,
        state: join.state,
        request: join.request,
        waiting_on: join.waiting_on,
    }
}

impl TryFrom<PersonRequestListItem> for PersonRequestListItemResponse {
    type Error = ApiProblem;
    fn try_from(item: PersonRequestListItem) -> Result<Self, Self::Error> {
        Ok(Self {
            taken_back_decisions: item.taken_back_decisions,
            cause: item.cause,
            reason: item.reason,
            reason_code: item.reason_code,
            reason_values: item.reason_values,
            agent_join: item.agent_join.map(agent_join_response),
            decisions: item.decisions,
            deciders: item.deciders,
            words: item.words,
            words_removed: item.words_removed,
            already_holds: item.already_holds,
            already_holds_code: item.already_holds_code,
            already_holds_values: item.already_holds_values,
            resolution: item.resolution,
            hold: item.hold,
            receipts: item.receipts,
            kind: item.kind,
            verb: item.verb,
            space: item.space.map(Into::into),
            blocking: item.blocking,
            holds_up: item.holds_up,
            due: item.due,
            acknowledged: item.acknowledged,
            hand_offs: item
                .hand_offs
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            held_space_detail: item.held_space_detail,
            fold: item.fold,
            agent_open_count: item.agent_open_count,
            task: item
                .task
                .map(|task| RequestTaskResponse::for_source(task, item.source_task_title)),
            check_id: item.check_id,
            id: item.id,
            key: item.key,
            short_link: item.short_link,
            status: item.status.into(),
            state: item.state,
            asker: item.asker,
            asked_at: item.asked_at,
            requested_by: item.requested_by,
            requester_agent_id: item.requester_agent_id,
            requester_agent_name: item.requester_agent_name,
            waits_on: item.waits_on,
            target: item.target.map(Into::into),
            proposals: item
                .proposals
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            assignments: item
                .assignments
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            created_at: api_time(item.created_at)?,
        })
    }
}
impl TryFrom<PersonRequest> for PersonRequestResponse {
    type Error = ApiProblem;
    fn try_from(request: PersonRequest) -> Result<Self, Self::Error> {
        Self::from_read(request, RequestDetailView::Standard)
    }
}

impl PersonRequestResponse {
    fn from_read(mut request: PersonRequest, view: RequestDetailView) -> Result<Self, ApiProblem> {
        if view == RequestDetailView::Standard {
            request.details.source_task_title = None;
        }
        Ok(Self {
            details: (*request.details).try_into()?,
            from_task_key: request.from_task_key,
            decided_by: request.decided_by,
            decided_at: optional_time(request.decided_at)?,
        })
    }
}
impl<R: Into<RequestRead<PersonRequest>>> TryFrom<SubmittedPersonRequest<R>> for SubmittedResponse {
    type Error = ApiProblem;
    fn try_from(submitted: SubmittedPersonRequest<R>) -> Result<Self, Self::Error> {
        Ok(match submitted.person_request.into() {
            RequestRead::Full(request) => Self::Full {
                say: submitted.say,
                address: submitted.address,
                request: Box::new(request.try_into()?),
                removed: submitted.removed,
                proposal_ids: submitted.proposal_ids,
                task_title: submitted.task_title,
            },
            RequestRead::Waiting { say, address } => Self::Notice {
                say,
                address,
                proposal_ids: submitted.proposal_ids,
            },
        })
    }
}
impl RevisedResponse {
    async fn replayed(
        state: &lorebay_core::LibraryState,
        caller: &lorebay_core::Caller,
        request: PersonRequest,
        proposal_id: String,
    ) -> Result<Self, ApiProblem> {
        let request = present_person_request(state, caller, request).await?;
        let settings = state.settings();
        Ok(match request {
            RequestRead::Full(request) => Self::Full {
                outcome: WriteOutcome::Done,
                say: rule_words(settings, &request).map(str::to_owned),
                request: Box::new(request.try_into()?),
                proposal_id,
                was_outdated: None,
                removed: Vec::new(),
            },
            RequestRead::Waiting { say, address } => Self::Notice {
                outcome: WriteOutcome::Done,
                say,
                address,
                proposal_id,
            },
        })
    }

    fn from_revised(
        settings: &LibrarySettings,
        revised: RevisedPersonRequest,
    ) -> Result<Self, ApiProblem> {
        Ok(Self::Full {
            outcome: WriteOutcome::Done,
            say: rule_words(settings, &revised.person_request).map(str::to_owned),
            request: Box::new(revised.person_request.try_into()?),
            removed: revised.removed,
            proposal_id: revised.proposal_id,
            was_outdated: Some(revised.was_outdated),
        })
    }
}

impl TryFrom<WaitingQuery> for WaitingRequestFilters {
    type Error = ApiProblem;
    fn try_from(query: WaitingQuery) -> Result<Self, Self::Error> {
        for (field, value) in [("space", &query.space), ("agent", &query.agent)] {
            if value.as_ref().is_some_and(|value| value.contains('\0')) {
                return Err(ApiProblem::invalid(
                    field,
                    "invalid",
                    message!(core_messages, "core-validation-failed-nul-byte"),
                ));
            }
        }
        for (field, value) in [("after", &query.after), ("as_of", &query.as_of)] {
            if value.is_some() {
                return Err(ApiProblem::invalid(
                    field,
                    "invalid",
                    message!(
                        messages,
                        "web-api-validation-failed-inbox-view-only",
                        field = Value::Text(field.to_owned())
                    ),
                ));
            }
        }
        let view = match query.view.as_deref().unwrap_or("waiting") {
            "waiting" => WaitingRequestView::Waiting,
            "also_decide" => WaitingRequestView::AlsoDecide,
            _ => {
                return Err(ApiProblem::invalid(
                    "view",
                    "invalid",
                    message!(messages, "web-api-validation-failed-waiting-view"),
                ));
            }
        };
        let order = match query.order.as_deref().unwrap_or("due") {
            "due" => WaitingRequestOrder::Due,
            "oldest" => WaitingRequestOrder::Oldest,
            "space" => WaitingRequestOrder::Space,
            "kind" => WaitingRequestOrder::Kind,
            _ => {
                return Err(ApiProblem::invalid(
                    "order",
                    "invalid",
                    message!(messages, "web-api-validation-failed-waiting-order"),
                ));
            }
        };
        Ok(Self {
            view,
            order,
            space: query.space,
            kind: query.kind,
            agent: query.agent,
        })
    }
}

impl TryFrom<InboxRequestsPage> for InboxResponse {
    type Error = ApiProblem;
    fn try_from(page: InboxRequestsPage) -> Result<Self, Self::Error> {
        Ok(Self {
            as_of: api_time(page.as_of)?,
            items: page
                .items
                .into_iter()
                .map(|item| {
                    Ok(InboxItemResponse {
                        request: item.request.try_into()?,
                        position: item.position,
                        shown_at: optional_time(item.shown_at)?,
                        decided_at: optional_time(item.decided_at)?,
                    })
                })
                .collect::<Result<_, ApiProblem>>()?,
            next_cursor: page.next_cursor,
        })
    }
}

impl TryFrom<WaitingRequestsPage> for WaitingResponse {
    type Error = ApiProblem;
    fn try_from(page: WaitingRequestsPage) -> Result<Self, Self::Error> {
        Ok(Self {
            server_time: api_time(page.server_time)?,
            head: page
                .head
                .map(|head| {
                    Ok::<_, ApiProblem>(WaitingHeadResponse {
                        total: head.total,
                        blocking: head.blocking,
                        oldest_asked_at: optional_time(head.oldest_asked_at)?,
                        by_verb: WaitingVerbResponse {
                            answer: head.by_verb.answer,
                            approve: head.by_verb.approve,
                            review: head.by_verb.review,
                            decide: head.by_verb.decide,
                        },
                    })
                })
                .transpose()?,
            items: page
                .items
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<_, _>>()?,
            next_cursor: page.next_cursor,
            also_decide: page
                .also_decide
                .map(|items| items.into_iter().map(TryInto::try_into).collect())
                .transpose()?,
            also_decide_count: page.also_decide_count,
            resolved_today_count: page.resolved_today_count,
            resolved: page
                .resolved
                .map(|items| {
                    items
                        .into_iter()
                        .map(|item| {
                            Ok::<_, ApiProblem>(ResolvedWaitingResponse {
                                request: item.request.try_into()?,
                                decided_by: item.decided_by,
                                decided_at: api_time(item.decided_at)?,
                            })
                        })
                        .collect::<Result<_, _>>()
                })
                .transpose()?,
            counts: page.counts,
        })
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/requests",
    operation_id = "list_requests",
    description = "List a space's requests or the caller's relayed decisions in that space.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        SpaceRequestsQuery,
    ),
    responses(
        (status = 200, body = SpaceRequestsResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<SpaceRequestsQuery>,
) -> Result<Json<SpaceRequestsResponse>, ApiProblem> {
    refuse_fields(&[
        ("space", &query.space),
        ("order", &query.order),
        ("after", &query.after),
        ("as_of", &query.as_of),
    ])?;
    match query.view.as_deref() {
        Some("relayed") => {
            refuse_fields(&[("status", &query.status), ("keyword", &query.keyword)])?;
            let filters = WaitingRequestFilters {
                space: Some(path.space),
                agent: query.agent,
                kind: query.kind,
                ..Default::default()
            };
            let page =
                list_relayed_decisions(state.library(), &caller, page_options(&page), filters)
                    .await?;
            return Ok(Json(SpaceRequestsResponse::Relayed(page)));
        }
        None | Some("all") => {}
        _ => {
            return Err(ApiProblem::invalid(
                "view",
                "invalid",
                message!(messages, "web-api-validation-failed-relayed-view"),
            ));
        }
    }
    let filters = query.try_into()?;
    let page = list_request_reads(
        state.library(),
        &caller,
        &path.space,
        page_options(&page),
        filters,
    )
    .await?;
    Ok(Json(SpaceRequestsResponse::All {
        items: page
            .items
            .into_iter()
            .map(|item| item.try_map(PersonRequestListItemResponse::try_from))
            .collect::<Result<_, _>>()?,
        next_cursor: page.next_cursor,
    }))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}",
    operation_id = "get_request",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("request" = String, Path, description = "The request's key or ID"),
        OpeningQuery,
    ),
    responses(
        (status = 200, body = RequestRead<ReadRequestResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RequestPath>,
    ApiQuery(query): ApiQuery<OpeningQuery>,
) -> Result<Json<RequestRead<ReadRequestResponse>>, ApiProblem> {
    let opening = opening_id(&state, query.opening.as_deref())?;
    let library = state.library();
    let request = read_person_request(library, &caller, &path.space, &path.request).await?;
    read_answer(library, &caller, (request, query.detail_view(), opening)).await
}

async fn read_answer(
    state: &LibraryState,
    caller: &Caller,
    (request, view, opening): (PersonRequest, RequestDetailView, Option<Uuid>),
) -> Result<Json<RequestRead<ReadRequestResponse>>, ApiProblem> {
    let mut request = match present_person_request(state, caller, request).await? {
        RequestRead::Full(request) => request,
        RequestRead::Waiting { say, address } => {
            return Ok(Json(RequestRead::Waiting { say, address }));
        }
    };
    record_pickup_if_needed(state, caller, &mut request).await?;
    record_request_opening_if_needed(state, caller, &request, opening).await?;
    record_proposal_views_if_needed(state, caller, &mut request).await?;
    let say = approval_words(state, caller, &request)
        .await?
        .or_else(|| rule_words(state.settings(), &request).map(str::to_owned));
    let step_up = read_request_step_up(state, caller, &request).await?;
    let interval = matches!(request.details.status, PersonRequestStatus::Pending)
        .then_some(lorebay_core::APPROVAL_POLL_INTERVAL_SECONDS);
    let request = PersonRequestResponse::from_read(request, view)?;
    Ok(Json(RequestRead::Full(ReadRequestResponse {
        interval,
        say,
        step_up,
        request,
    })))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose",
    operation_id = "propose_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = SubmitRequest,
    responses(
        (status = 201, body = SubmittedBatchResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.entry_removed; knowledge.path_taken; knowledge.rules_limit_reached; knowledge.version_changed; task.not_holder; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn submit<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<SubmitRequest>,
) -> Result<(StatusCode, Json<SubmittedBatchResponse>), ApiProblem> {
    let mut request = request;
    let (space, ids, contents) =
        prepare_submission(&state, &caller, &path.space, &mut request, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/propose",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::SubmitPersonRequest,
        target: CallTarget::Space(&space),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let source = match &request.task_id {
        Some(task) => PersonRequestSource::Task(TaskTarget {
            path_space: Some(&space),
            task_id: task.expose(),
        }),
        None => PersonRequestSource::Space(&space),
    };
    let submitted = match write_once(state.library(), call, async |write| {
        let submitted = submit_person_requests(write, &caller, source, contents).await?;
        let ids = submitted
            .iter()
            .flat_map(|request| &request.proposal_ids)
            .map(|id| Uuid::parse_str(id).map_err(anyhow::Error::from))
            .collect::<Result<Vec<_>, _>>()?;
        Ok::<_, ApiProblem>((
            submitted,
            RecordedOutcome {
                status: 201_u16,
                result_ids: ids,
                erasure_entry_id: None,
            },
        ))
    })
    .await?
    {
        Written::First(submitted) => SubmittedBatchResponse::from_submitted(submitted)?,
        Written::Repeated(outcome) => SubmittedBatchResponse::from_submitted(
            read_submitted_person_requests(state.library(), &caller, &outcome.result_ids).await?,
        )?,
    };
    Ok((StatusCode::CREATED, Json(submitted)))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
    operation_id = "list_request_revisions",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("request" = String, Path, description = "The request's key or ID"),
        RevisionsQuery,
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<RequestRevisionResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn revisions<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RequestPath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<RevisionsQuery>,
) -> Result<Json<Page<RequestRevisionResponse>>, ApiProblem> {
    let target = ProposalRevisionsTarget::builder()
        .space(path.space.as_str())
        .request(path.request.as_str())
        .proposal_id(query.proposal_id.as_deref())
        .build();
    let page =
        list_request_revisions(state.library(), &caller, target, page_options(&page)).await?;
    Ok(Json(api_page(page)?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
    operation_id = "revise_request",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("request" = String, Path, description = "The request's key or ID"),
    ),
    request_body = ReviseRequest,
    responses(
        (status = 201, body = RevisedResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; goal.gates_owner_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.proposal_out_of_date; knowledge.rules_limit_reached; goal.decider_not_allowed; request.already_decided; request.already_stale; request.already_withdrawn; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn revise<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RequestPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ReviseRequest>,
) -> Result<(StatusCode, Json<RevisedResponse>), ApiProblem> {
    let proposal_id = request.proposal_id.clone();
    let revision = request.clone().try_into()?;
    let operation = WriteOperation::RevisePersonRequest;
    let space = if key.is_some() {
        resolve_write_space(state.library(), &caller, &path.space, operation).await?
    } else {
        path.space.clone()
    };
    let request_id = if key.is_some() {
        read_person_request(state.library(), &caller, &space, &path.request)
            .await?
            .details
            .id
    } else {
        path.request.clone()
    };
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&request_id).map_err(anyhow::Error::from)?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Space(&space),
    };
    let response = match write_once(state.library(), call, async |write| {
        let revised = revise_person_request(write, &caller, &space, &request_id, revision).await?;
        revision_outcome(revised)
    })
    .await?
    {
        Written::First(revised) => {
            RevisedResponse::from_revised(state.library().settings(), revised)?
        }
        Written::Repeated(outcome) => {
            replay_revision(&state, &caller, outcome, proposal_id).await?
        }
    };
    Ok((StatusCode::CREATED, Json(response)))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
    operation_id = "approve_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal UUID"),
    ),
    request_body = DecisionRequest,
    responses(
        (status = 200, body = ApproveKnowledgeResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; knowledge.batch_not_viewed; knowledge.path_taken; knowledge.proposal_changed; knowledge.proposal_out_of_date; knowledge.proposal_stale; knowledge.step_up_required; request.already_decided; request.already_withdrawn; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn approve<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<DecisionRequest>,
) -> Result<Response, ApiProblem> {
    if caller.is_agent() && request.all.is_some() {
        return Err(CallerError::PersonRequired.into());
    }
    if request.all == Some(true) {
        return Box::pin(approve_all(state, caller, path, key, request)).await;
    }
    Box::pin(approve_single(state, caller, path, key, request)).await
}

async fn approve_single<S: WebApiState>(
    state: S,
    caller: Caller,
    path: ProposalPath,
    key: Option<IdempotencyKey>,
    request: DecisionRequest,
) -> Result<Response, ApiProblem> {
    let hash = request.hash.clone().unwrap_or_default();
    if hash.trim().is_empty() || hash.contains('\0') {
        return Err(PersonRequestError::InvalidHash.into());
    }
    let space = resolve_approve_space(&state, &caller, key.is_some(), &path.space).await?;
    let keyed = keyed_approve(&caller, key, &space, &path.proposal, &request)?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ApprovePersonRequest,
        target: CallTarget::Space(&space),
    };
    let edit = request
        .edit
        .clone()
        .map(|edit| ApprovalEdit::new(edit.path, edit.name.into(), edit.summary, edit.content))
        .transpose()?;
    let input = (hash, request.quote, edit);
    let has_edit = input.2.is_some();
    let proposal_uuid = Uuid::parse_str(&path.proposal).map_err(|_| ApiProblem::not_found())?;
    let refusal = |exit: &ProposalApproveExit| match exit {
        ProposalApproveExit::Problem(problem) if !caller.is_agent() => {
            recorded_refusal_status(problem)
        }
        _ => None,
    };
    let written = write_once_or_release_or_refuse(state.library(), call, refusal, async |write| {
        let outcome =
            approve_person_request_with_edit(write, &caller, &space, &path.proposal, input)
                .await
                .map_err(|error| match error {
                    // An edit that can't ride the handoff must fail visibly instead of returning 202.
                    PersonRequestError::NeedsClick(wait) if has_edit => {
                        ProposalApproveExit::Problem(PersonRequestError::NeedsClick(wait).into())
                    }
                    other => ProposalApproveExit::from(other),
                })?;
        Ok(approve_once_outcome(proposal_uuid, outcome))
    })
    .await;
    match Box::pin(finish_approve_body(
        &state,
        &caller,
        &path.proposal,
        keyed.as_ref(),
        written,
    ))
    .await?
    {
        Ok(body) => {
            Ok((StatusCode::OK, Json(ApproveKnowledgeResponse::Single(body))).into_response())
        }
        Err(waiting) => Ok(waiting),
    }
}

async fn resolve_approve_space<S: WebApiState>(
    state: &S,
    caller: &Caller,
    has_key: bool,
    space: &str,
) -> Result<String, ApiProblem> {
    if has_key {
        Ok(read_space(state.library(), caller, space).await?.id)
    } else {
        Ok(space.to_owned())
    }
}

async fn approve_all<S: WebApiState>(
    state: S,
    caller: Caller,
    path: ProposalPath,
    key: Option<IdempotencyKey>,
    request: DecisionRequest,
) -> Result<Response, ApiProblem> {
    caller.person()?;
    validate_approve_all_request(&request)?;
    let space = resolve_approve_space(&state, &caller, key.is_some(), &path.space).await?;
    let keyed = keyed_approve(&caller, key, &space, &path.proposal, &request)?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ApprovePersonRequest,
        target: CallTarget::Space(&space),
    };
    let written = write_once(state.library(), call, async |write| {
        let result = approve_knowledge_batch(write, &caller, &space, &path.proposal)
            .await
            .map_err(ProposalApproveExit::from)?;
        let outcome = RecordedOutcome::builder()
            .status(200_u16)
            .result_ids(vec![result.run_id])
            .build();
        Ok::<_, ProposalApproveExit>((result, outcome))
    })
    .await;
    finish_approve_all(&state, &caller, &space, written).await
}

async fn finish_approve_all<S: WebApiState>(
    state: &S,
    caller: &Caller,
    space: &str,
    written: Result<Written<lorebay_core::KnowledgeBatchApproval>, ProposalApproveExit>,
) -> Result<Response, ApiProblem> {
    let written = match written {
        Ok(written) => written,
        Err(ProposalApproveExit::NeedsClick(wait)) => {
            return Ok((
                StatusCode::ACCEPTED,
                Json(WaitingApprovalResponse::from(*wait)),
            )
                .into_response());
        }
        Err(ProposalApproveExit::Problem(problem)) => return Err(problem),
        Err(ProposalApproveExit::RuleRelay { problem, .. }) => return Err(problem),
    };
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) => {
            authorize_repeat(
                state.library(),
                caller,
                WriteOperation::ApprovePersonRequest,
                CallTarget::Space(space),
            )
            .await?;
            read_knowledge_batch_approval_run(state.library(), caller, space, outcome.result_ids[0])
                .await?
        }
    };
    let response = ApproveKnowledgeBatchResponse::try_from(result)?;
    Ok((
        StatusCode::OK,
        Json(ApproveKnowledgeResponse::Batch(response)),
    )
        .into_response())
}

fn validate_approve_all_request(request: &DecisionRequest) -> Result<(), ApiProblem> {
    for (field, present) in [
        ("hash", request.hash.is_some()),
        ("edit", request.edit.is_some()),
        ("quote", request.quote.is_some()),
    ] {
        if present {
            return Err(ApiProblem::invalid(
                field,
                "invalid",
                message!(
                    messages,
                    "web-api-validation-failed-field-not-accepted",
                    field = Value::Text(field.to_owned())
                ),
            ));
        }
    }
    Ok(())
}

fn approve_once_outcome(
    proposal_uuid: Uuid,
    outcome: ApprovePersonRequestOutcome,
) -> OnceOutcome<ApproveResult> {
    match outcome {
        ApprovePersonRequestOutcome::Done {
            request,
            removed,
            applied,
        } => {
            let mut result_ids = vec![proposal_uuid];
            if let Some(applied) = applied.as_ref()
                && let Ok(version_id) = Uuid::parse_str(&applied.version_id)
            {
                result_ids.push(version_id);
                if applied.edited
                    && let Some(editor_id) = applied
                        .edited_by
                        .as_ref()
                        .and_then(|person| Uuid::parse_str(&person.id).ok())
                {
                    result_ids.push(editor_id);
                }
            }
            OnceOutcome::Record(
                ApproveResult::Done(
                    PersonRequestWrite {
                        request: *request,
                        removed,
                    },
                    applied,
                ),
                RecordedOutcome {
                    status: 200_u16,
                    result_ids,
                    erasure_entry_id: None,
                },
            )
        }
        ApprovePersonRequestOutcome::Waiting(wait) => {
            OnceOutcome::Release(ApproveResult::Waiting(wait))
        }
    }
}

fn keyed_approve(
    caller: &lorebay_core::Caller,
    key: Option<IdempotencyKey>,
    space: &str,
    proposal: &str,
    request: &DecisionRequest,
) -> Result<Option<lorebay_http::KeyedWrite>, ApiProblem> {
    let ids = if key.is_some() {
        vec![
            Uuid::parse_str(space).map_err(anyhow::Error::from)?,
            Uuid::parse_str(proposal).map_err(|_| ApiProblem::not_found())?,
        ]
    } else {
        Vec::new()
    };
    keyed_write(
        caller,
        key,
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
            ids,
        ),
        Some(request),
    )
}

pub(super) fn append_say(existing: Option<String>, copy: Option<String>) -> Option<String> {
    match (existing, copy) {
        (Some(existing), Some(copy)) => Some(format!("{existing} {copy}")),
        (existing, copy) => existing.or(copy),
    }
}

enum ApproveResult {
    Done(PersonRequestWrite, Option<AppliedKnowledgeVersion>),
    Waiting(StepUpWait),
}

fn done_write(
    written: Result<Written<PersonRequestWrite>, ProposalApproveExit>,
) -> Result<Written<ApproveResult>, ProposalApproveExit> {
    written.map(|value| match value {
        Written::First(write) => Written::First(ApproveResult::Done(write, None)),
        Written::Repeated(outcome) => Written::Repeated(outcome),
    })
}

async fn finish_approve<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    proposal: &str,
    keyed: Option<&lorebay_http::KeyedWrite>,
    written: Result<Written<ApproveResult>, ProposalApproveExit>,
) -> Result<Response, ApiProblem> {
    match finish_approve_body(state, caller, proposal, keyed, written).await? {
        Ok(body) => Ok((StatusCode::OK, Json(body)).into_response()),
        Err(waiting) => Ok(waiting),
    }
}

async fn finish_approve_body<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    proposal: &str,
    keyed: Option<&lorebay_http::KeyedWrite>,
    written: Result<Written<ApproveResult>, ProposalApproveExit>,
) -> Result<Result<DeclinedRequestResponse, Response>, ApiProblem> {
    let settings = state.library().settings();
    let mut response = match written {
        Ok(Written::First(ApproveResult::Done(written, applied))) => {
            DeclinedRequestResponse::from_approval(settings, written, applied)?
        }
        Err(ProposalApproveExit::NeedsClick(wait)) => {
            return Ok(Err((
                StatusCode::ACCEPTED,
                Json(WaitingApprovalResponse::from(*wait)),
            )
                .into_response()));
        }
        Ok(Written::First(ApproveResult::Waiting(wait))) => {
            if caller.channel == Some(ActorChannel::Cli)
                && wait.destination.is_some()
                && let Some(reference) = &wait.request_id
                && let Ok(request_id) = Uuid::parse_str(reference)
            {
                record_step_up_opener(state.library(), caller, request_id, None, None).await?;
            }
            return Ok(Err((
                StatusCode::ACCEPTED,
                Json(WaitingApprovalResponse::from(wait)),
            )
                .into_response()));
        }
        Ok(Written::Repeated(outcome)) => finish_repeated_approve(state, caller, &outcome).await?,
        Err(ProposalApproveExit::RuleRelay {
            request_id,
            tool_name,
            problem,
        }) => {
            record_step_up_opener(state.library(), caller, request_id, Some(&tool_name), None)
                .await?;
            return Err(problem);
        }
        Err(ProposalApproveExit::Problem(problem)) => {
            keep_refusal(state.library(), caller, keyed, &problem).await;
            return Err(problem);
        }
    };
    if let DeclinedRequestResponse::Full { say, .. } = &mut response {
        *say = append_say(
            say.take(),
            lorebay_core::relay_copy_say(
                state.library(),
                caller,
                WriteOperation::ApprovePersonRequest,
                proposal,
            )
            .await?,
        );
    }
    Ok(Ok(response))
}

async fn finish_repeated_approve<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    outcome: &RecordedOutcome,
) -> Result<DeclinedRequestResponse, ApiProblem> {
    let written = repeated_write(state.library(), caller, outcome).await?;
    let request = match written {
        RequestRead::Full(request) => request,
        RequestRead::Waiting { say, address } => {
            return Ok(DeclinedRequestResponse::Notice {
                outcome: WriteOutcome::Done,
                say,
                address,
            });
        }
    };
    let written = PersonRequestWrite {
        request,
        removed: Vec::new(),
    };
    let applied = if outcome.result_ids.len() >= 2 {
        lorebay_core::read_applied_knowledge_version(
            state.library(),
            caller,
            (
                outcome.result_ids[0],
                outcome.result_ids[1],
                outcome.result_ids.get(2).copied(),
            ),
        )
        .await?
    } else {
        None
    };
    DeclinedRequestResponse::from_approval(state.library().settings(), written, applied)
}

/// What a repeated decision answers with: the request as it is now.
async fn repeated_write(
    state: &LibraryState,
    caller: &lorebay_core::Caller,
    outcome: &RecordedOutcome,
) -> Result<RequestRead<PersonRequest>, ApiProblem> {
    let id = outcome.result_ids[0].to_string();
    let (request, _) = read_person_request_by_proposal_id(state, caller, &id).await?;
    Ok(present_person_request(state, caller, request).await?)
}

pub(crate) enum ApproveExit {
    Problem(ApiProblem),
    Waiting(Box<StepUpWait>),
}

enum ProposalApproveExit {
    NeedsClick(Box<StepUpWait>),
    Problem(ApiProblem),
    RuleRelay {
        request_id: Uuid,
        tool_name: String,
        problem: ApiProblem,
    },
}

impl From<PersonRequestError> for ProposalApproveExit {
    fn from(error: PersonRequestError) -> Self {
        match error {
            PersonRequestError::NeedsClick(wait) => Self::NeedsClick(wait),
            PersonRequestError::RuleStepUpRelay {
                request_id,
                tool_name,
                detail,
            } => Self::RuleRelay {
                request_id,
                tool_name,
                problem: ApiProblem::new(REQUEST_RELAY_NOT_ALLOWED, detail),
            },
            other => Self::Problem(other.into()),
        }
    }
}

impl From<IdempotencyError> for ProposalApproveExit {
    fn from(error: IdempotencyError) -> Self {
        Self::Problem(error.into())
    }
}

impl From<SpaceError> for ProposalApproveExit {
    fn from(error: SpaceError) -> Self {
        Self::Problem(error.into())
    }
}

impl From<anyhow::Error> for ProposalApproveExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Problem(error.into())
    }
}

impl From<IdempotencyError> for ApproveExit {
    fn from(error: IdempotencyError) -> Self {
        Self::Problem(error.into())
    }
}

impl From<SpaceError> for ApproveExit {
    fn from(error: SpaceError) -> Self {
        Self::Problem(error.into())
    }
}

impl From<anyhow::Error> for ApproveExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Problem(error.into())
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
    operation_id = "decline_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal UUID"),
    ),
    request_body = RejectRequest,
    responses(
        (status = 200, body = DeclinedRequestResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; knowledge.proposal_changed; knowledge.proposal_stale; request.already_decided; request.already_withdrawn; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn decline<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    (headers, key): (HeaderMap, Option<IdempotencyKey>),
    ApiJson(request): ApiJson<RejectRequest>,
) -> Result<Response, ApiProblem> {
    let mut rejection = request.rejection()?;
    rejection.from_step_up_page =
        caller.channel == Some(ActorChannel::Web) && is_step_up_channel(&headers);
    let space = if key.is_some() {
        let space = read_space(state.library(), &caller, &path.space).await?;
        space.id
    } else {
        path.space.clone()
    };
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.proposal).map_err(|_| ApiProblem::not_found())?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RejectPersonRequest,
        target: CallTarget::Space(&space),
    };
    let records_refusal = !caller.is_agent();
    let refusal = |exit: &ProposalApproveExit| match exit {
        ProposalApproveExit::Problem(problem) if records_refusal => {
            recorded_refusal_status(problem)
        }
        _ => None,
    };
    let written = write_once_or_refuse(state.library(), call, refusal, async |write| {
        let request = reject_person_request(write, &caller, &space, &path.proposal, rejection)
            .await
            .map_err(ProposalApproveExit::from)?;
        let id = Uuid::parse_str(&path.proposal)
            .map_err(|_| ProposalApproveExit::Problem(ApiProblem::not_found()))?;
        Ok::<_, ProposalApproveExit>((
            request,
            RecordedOutcome::builder()
                .status(200_u16)
                .result_ids(vec![id])
                .build(),
        ))
    })
    .await;
    Box::pin(finish_approve(
        &state,
        &caller,
        &path.proposal,
        keyed.as_ref(),
        done_write(written),
    ))
    .await
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ViewProposalRequest {
    hash: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct BatchViewedCountResponse {
    viewed: u64,
    of: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ViewKnowledgeResponse {
    outcome: WriteOutcome,
    proposal: Box<KnowledgeProposalResponse>,
    batch: BatchViewedCountResponse,
}

impl TryFrom<ViewKnowledgeResult> for ViewKnowledgeResponse {
    type Error = ApiProblem;

    fn try_from(result: ViewKnowledgeResult) -> Result<Self, Self::Error> {
        let BatchViewedCount { viewed, of } = result.batch;
        Ok(Self {
            outcome: WriteOutcome::Done,
            proposal: Box::new((*result.proposal).try_into()?),
            batch: BatchViewedCountResponse { viewed, of },
        })
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/view",
    operation_id = "view_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal UUID"),
    ),
    request_body = ViewProposalRequest,
    responses(
        (status = 200, body = ViewKnowledgeResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "knowledge.proposal_changed; knowledge.proposal_out_of_date; knowledge.proposal_stale; request.already_decided; request.already_withdrawn; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn view<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ViewProposalRequest>,
) -> Result<Json<ViewKnowledgeResponse>, ApiProblem> {
    caller.person()?;
    if request.hash.trim().is_empty() || request.hash.contains('\0') {
        return Err(PersonRequestError::InvalidHash.into());
    }
    let space = if key.is_some() {
        let space = read_space(state.library(), &caller, &path.space).await?;
        space.id
    } else {
        path.space.clone()
    };
    let proposal_uuid = Uuid::parse_str(&path.proposal).map_err(|_| ApiProblem::not_found())?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/view",
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                proposal_uuid,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ViewKnowledge,
        target: CallTarget::Space(&space),
    };
    let hash = request.hash;
    let written = write_once(state.library(), call, async |write| {
        let result = view_knowledge(write, &caller, &space, &path.proposal, hash).await?;
        Ok::<_, ApiProblem>((
            result,
            RecordedOutcome {
                status: 200_u16,
                result_ids: vec![proposal_uuid],
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(_) => {
            read_viewed_knowledge(state.library(), &caller, &space, &path.proposal).await?
        }
    };
    Ok(Json(result.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss",
    operation_id = "dismiss_knowledge",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("proposal" = String, Path, description = "The proposal UUID"),
    ),
    responses(
        (status = 200, body = DeclinedRequestResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; knowledge.proposal_stale; request.already_decided; request.already_withdrawn; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn dismiss<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ProposalPath>,
    key: Option<IdempotencyKey>,
) -> Result<Response, ApiProblem> {
    caller.person()?;
    let space = if key.is_some() {
        let space = read_space(state.library(), &caller, &path.space).await?;
        space.id
    } else {
        path.space.clone()
    };
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss",
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.proposal).map_err(|_| ApiProblem::not_found())?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(&caller, key, call, None::<&RejectRequest>)?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::DismissKnowledge,
        target: CallTarget::Space(&space),
    };
    let records_refusal = !caller.is_agent();
    let refusal = |exit: &ProposalApproveExit| match exit {
        ProposalApproveExit::Problem(problem) if records_refusal => {
            recorded_refusal_status(problem)
        }
        _ => None,
    };
    let written = write_once_or_refuse(state.library(), call, refusal, async |write| {
        let request = lorebay_core::dismiss_person_request(write, &caller, &space, &path.proposal)
            .await
            .map_err(ProposalApproveExit::from)?;
        let id = Uuid::parse_str(&path.proposal)
            .map_err(|_| ProposalApproveExit::Problem(ApiProblem::not_found()))?;
        Ok::<_, ProposalApproveExit>((
            request,
            RecordedOutcome::builder()
                .status(200_u16)
                .result_ids(vec![id])
                .build(),
        ))
    })
    .await;
    Box::pin(finish_approve(
        &state,
        &caller,
        &path.proposal,
        keyed.as_ref(),
        done_write(written),
    ))
    .await
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/requests",
    operation_id = "list_waiting_requests",
    description = "People read their waiting, also_decide, relayed or, from a web session while inbox is released, inbox view. The inbox lists every request that waited on them, open, resolved or withdrawn in 90 days unless the server sets another time, newest or oldest by its open, resolved or withdrawn time as of as_of (withdrawn items include shown_at and decided_at), paged by after or cursor. Agents read waiting and relayed. In waiting, admitted, policy-allowed spaces provide request summaries and canonical addresses. Other spaces provide one unfiltered aggregate count. Default agent order is Blocking first, then soonest due, then oldest. Text includes a separate also-decide count. Cursors page items. The relayed view lists decisions recorded in the person's name in readable spaces, newest first, with optional space, agent and kind filters. Shared-channel sign-ins receive generic request text and addresses in both views. They cannot filter by kind or agent or order by kind.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        PageQuery,
        WaitingQuery,
    ),
    responses(
        (status = 200, body = NamespaceWaitingResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only (agents requesting also_decide); caller.browser_only (agents requesting inbox); agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; agent.not_named", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
#[expect(
    clippy::too_many_lines,
    reason = "one route dispatches the inbox view and the waiting views"
)]
pub(crate) async fn list_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    page: PageQuery,
    ApiQuery(query): ApiQuery<WaitingQuery>,
) -> Result<Json<NamespaceWaitingResponse>, ApiProblem> {
    if query.view.as_deref() == Some("relayed") {
        let filters = query.relayed_filters()?;
        let page =
            list_relayed_decisions(state.library(), &caller, page_options(&page), filters).await?;
        return Ok(Json(NamespaceWaitingResponse::Relayed(page)));
    }
    if query.view.as_deref() == Some("inbox") {
        if !state
            .library()
            .settings()
            .released
            .contains(lorebay_core::INBOX_SURFACE)
        {
            return Err(lorebay_http::feature_unsupported("inbox").into());
        }
        if caller.is_agent() {
            return Err(PersonRequestError::BrowserOnly.into());
        }
        let order = match query.order.as_deref().unwrap_or("newest") {
            "newest" => InboxOrder::Newest,
            "oldest" => InboxOrder::Oldest,
            _ => {
                return Err(ApiProblem::invalid(
                    "order",
                    "invalid",
                    message!(messages, "web-api-validation-failed-inbox-order"),
                ));
            }
        };
        let as_of = query
            .as_of
            .as_deref()
            .map(|value| {
                DateTime::parse_from_rfc3339(value)
                    .map(|time| time.timestamp_millis())
                    .map_err(|_| {
                        let detail = message!(messages, "web-api-validation-failed-as-of-format");
                        ApiProblem::invalid("as_of", "invalid", detail)
                    })
            })
            .transpose()?;
        let filters = InboxRequestFilters {
            order,
            space: query.space.clone(),
            kind: query.kind.clone(),
            agent: query.agent.clone(),
        };
        let place = InboxPlace {
            after: query.after.clone(),
            as_of,
        };
        let page = list_inbox_requests(
            state.library(),
            &caller,
            page_options(&page),
            filters,
            place,
        )
        .await?;
        return Ok(Json(NamespaceWaitingResponse::Inbox(page.try_into()?)));
    }
    let filters: WaitingRequestFilters = query.try_into()?;
    if caller.is_agent() {
        let page =
            list_agent_waiting_requests(state.library(), &caller, page_options(&page), filters)
                .await?;
        return Ok(Json(NamespaceWaitingResponse::Agent(page.try_into()?)));
    }
    let zone = if filters.view == WaitingRequestView::Waiting {
        state
            .caller_time_zone(caller.person_id())
            .await
            .map_err(|error| ApiProblem::internal(error.as_ref()))?
    } else {
        None
    };
    let page = list_waiting_requests(
        state.library(),
        &caller,
        page_options(&page),
        filters,
        zone.as_deref(),
    )
    .await?;
    Ok(Json(NamespaceWaitingResponse::Person(page.try_into()?)))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/requests/{request}",
    operation_id = "get_namespace_request",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("request" = String, Path, description = "The request's key or ID"),
        OpeningQuery,
    ),
    responses(
        (status = 200, body = RequestRead<ReadRequestResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "A refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespaceRequestPath>,
    ApiQuery(query): ApiQuery<OpeningQuery>,
) -> Result<Json<RequestRead<ReadRequestResponse>>, ApiProblem> {
    let opening = opening_id(&state, query.opening.as_deref())?;
    let library = state.library();
    let request = read_person_request_in_namespace(library, &caller, &path.request).await?;
    read_answer(library, &caller, (request, query.detail_view(), opening)).await
}

pub(crate) fn is_step_up_channel(headers: &HeaderMap) -> bool {
    let mut values = headers.get_all("Lorebay-Channel").iter();
    values
        .next()
        .filter(|_| values.next().is_none())
        .and_then(|value| value.to_str().ok())
        == Some("step-up")
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw", operation_id = "withdraw_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("request" = String, Path)), request_body = WithdrawRequest,
    responses(
        (status = 200, body = WithdrawResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "request.already_decided; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
    )
)]
pub(crate) async fn withdraw<S: WebApiState>(
    State(state): State<S>,
    RecoveryCaller(caller, notice): RecoveryCaller,
    ApiPath(path): ApiPath<RequestPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<WithdrawRequest>,
) -> Result<Json<WithdrawResponse>, ApiProblem> {
    let notice = notice.as_ref().map(|notice| notice.sentence.as_str());
    withdraw_in(
        &state,
        (&caller, notice),
        (
            "/v1/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw",
            PersonRequestTarget::Space {
                space: &path.space,
                request: &path.request,
            },
        ),
        key,
        body,
    )
    .await
    .map_err(|error| error.with_departure(notice))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/requests/{request}/withdraw", operation_id = "withdraw_namespace_request",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"),  ("request" = String, Path)), request_body = WithdrawRequest,
    responses(
        (status = 200, body = WithdrawResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "request.already_decided; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
    )
)]
pub(crate) async fn withdraw_namespace<S: WebApiState>(
    State(state): State<S>,
    RecoveryCaller(caller, notice): RecoveryCaller,
    ApiPath(path): ApiPath<NamespaceRequestPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<WithdrawRequest>,
) -> Result<Json<WithdrawResponse>, ApiProblem> {
    let notice = notice.as_ref().map(|notice| notice.sentence.as_str());
    withdraw_in(
        &state,
        (&caller, notice),
        (
            "/v1/namespaces/{namespace}/requests/{request}/withdraw",
            PersonRequestTarget::Id(&path.request),
        ),
        key,
        body,
    )
    .await
    .map_err(|error| error.with_departure(notice))
}

async fn withdraw_in<S: WebApiState>(
    state: &S,
    (caller, notice): (&lorebay_core::Caller, Option<&str>),
    (route, target): (&str, PersonRequestTarget<'_>),
    key: Option<IdempotencyKey>,
    body: WithdrawRequest,
) -> Result<Json<WithdrawResponse>, ApiProblem> {
    let prepared = if key.is_some() {
        Some(prepare_person_request_withdrawal(state.library(), caller, target).await?)
    } else {
        None
    };
    let (target, ids) = if let Some(request) = &prepared {
        let mut ids = Vec::new();
        if let Some(space) = &request.details.space {
            ids.push(Uuid::parse_str(&space.id).map_err(anyhow::Error::from)?);
        }
        ids.push(Uuid::parse_str(&request.details.id).map_err(anyhow::Error::from)?);
        (PersonRequestTarget::Id(request.details.id.as_str()), ids)
    } else {
        (target, Vec::new())
    };
    let keyed = keyed_write(caller, key, ("POST", route, ids), Some(&body))?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::WithdrawRequest,
        target: match target {
            PersonRequestTarget::Id(id) => {
                CallTarget::Object(lorebay_core::TargetKind::Request, id)
            }
            PersonRequestTarget::Space { space, .. } => CallTarget::Space(space),
        },
    };
    let proposal = body.proposal.as_deref();
    let request = match write_once(state.library(), call, async |write| {
        let request = withdraw_person_request(write, caller, target, proposal).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![Uuid::parse_str(&request.details.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((request, outcome))
    })
    .await?
    {
        Written::First(request) => RequestRead::Full(request),
        Written::Repeated(outcome) => {
            let id = outcome.result_ids[0].to_string();
            present_person_request(
                state.library(),
                caller,
                read_person_request_after_withdrawal(state.library(), caller, &id).await?,
            )
            .await?
        }
    };
    Ok(Json(WithdrawResponse::from_read(request, notice)?))
}

impl WithdrawResponse {
    fn from_read(
        request: RequestRead<PersonRequest>,
        notice: Option<&str>,
    ) -> Result<Self, ApiProblem> {
        Ok(match request {
            RequestRead::Full(request) => Self::Full {
                request: Box::new(request.try_into()?),
                outcome: WriteOutcome::Done,
                notice: notice.map(str::to_owned),
            },
            RequestRead::Waiting { say, address } => Self::Notice {
                outcome: WriteOutcome::Done,
                say,
                address,
            },
        })
    }
}

pub(crate) fn routes<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    apply_body_limit(
        Router::new()
            .merge(person_requests_actions::routes())
            .route(
                "/namespaces/{namespace}/spaces/{space}/requests/{request}/withdraw",
                post(withdraw::<S>),
            )
            .route(
                "/namespaces/{namespace}/requests/{request}/withdraw",
                post(withdraw_namespace::<S>),
            )
            .route("/namespaces/{namespace}/requests", get(list_namespace::<S>))
            .route(
                "/namespaces/{namespace}/requests/{request}",
                get(read_namespace::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/requests",
                get(list::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/requests/{request}",
                get(read::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/decline",
                post(decline::<S>).fallback(static_method_refusal),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/dismiss",
                post(dismiss::<S>).fallback(static_method_refusal),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/view",
                post(view::<S>).fallback(static_method_refusal),
            ),
        sizes.request,
    )
    .merge(apply_body_limit(
        Router::new().route(
            "/namespaces/{namespace}/spaces/{space}/knowledge/propose",
            post(submit::<S>).fallback(static_method_refusal),
        ),
        sizes.knowledge,
    ))
    .merge(apply_body_limit(
        Router::new()
            .route(
                "/namespaces/{namespace}/spaces/{space}/requests/{request}/revisions",
                get(revisions::<S>).post(revise::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/knowledge/proposals/{proposal}/approve",
                post(approve::<S>).fallback(static_method_refusal),
            ),
        sizes.knowledge.max(sizes.request),
    ))
}

fn required_version(value: Option<i64>) -> Result<i64, ApiProblem> {
    value.ok_or_else(|| is_required("version"))
}

fn required(field: &str, value: Option<String>) -> Result<String, ApiProblem> {
    value.ok_or_else(|| is_required(field))
}

fn refuse_fields(fields: &[(&str, &Option<String>)]) -> Result<(), ApiProblem> {
    if let Some((field, _)) = fields.iter().find(|(_, value)| value.is_some()) {
        return Err(not_accepted(field));
    }
    Ok(())
}

fn is_required(field: &str) -> ApiProblem {
    let value = Value::Text(field.to_owned());
    let detail = message!(
        messages,
        "web-api-validation-failed-field-required",
        field = value
    );
    ApiProblem::invalid(field, "required", detail)
}

fn not_accepted(field: &str) -> ApiProblem {
    let value = Value::Text(field.to_owned());
    let detail = message!(
        messages,
        "web-api-validation-failed-field-not-accepted",
        field = value
    );
    ApiProblem::invalid(field, "invalid", detail)
}

async fn static_method_refusal(request: Request) -> Response {
    method_refusal(request.uri().path(), request.method(), "POST")
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AppliedVersionResponse {
    entry_id: String,
    version_id: String,
    version: i64,
    edited: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    edited_by: Option<PersonRequestPerson>,
}

impl From<AppliedKnowledgeVersion> for AppliedVersionResponse {
    fn from(applied: AppliedKnowledgeVersion) -> Self {
        Self {
            entry_id: applied.entry_id,
            version_id: applied.version_id,
            version: applied.version,
            edited: applied.edited,
            edited_by: applied.edited_by,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ApproveKnowledgeLeftOutResponse {
    proposal_id: String,
    code: String,
    message: String,
}

impl From<KnowledgeBatchLeftOut> for ApproveKnowledgeLeftOutResponse {
    fn from(item: KnowledgeBatchLeftOut) -> Self {
        Self {
            proposal_id: item.proposal_id,
            code: item.code,
            message: item.message,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ApproveKnowledgeBatchResponse {
    outcome: ApiUpToDateOutcome,
    approved: Vec<String>,
    left_out: Vec<ApproveKnowledgeLeftOutResponse>,
    request: Box<PersonRequestResponse>,
}

impl TryFrom<KnowledgeBatchApproval> for ApproveKnowledgeBatchResponse {
    type Error = ApiProblem;

    fn try_from(result: KnowledgeBatchApproval) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: result.outcome.into(),
            approved: result.approved,
            left_out: result.left_out.into_iter().map(Into::into).collect(),
            request: Box::new((*result.request).try_into()?),
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum ApproveKnowledgeResponse {
    Batch(ApproveKnowledgeBatchResponse),
    Single(DeclinedRequestResponse),
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum DeclinedRequestResponse {
    Full {
        outcome: WriteOutcome,
        #[serde(flatten)]
        request: Box<PersonRequestResponse>,
        #[serde(skip_serializing_if = "Vec::is_empty")]
        removed: Vec<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        say: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schema(nullable = false)]
        applied: Option<AppliedVersionResponse>,
    },
    // The receipt's fixed field count keeps the OpenAPI forms disjoint.
    #[schema(max_properties = 3)]
    Notice {
        outcome: WriteOutcome,
        say: String,
        address: String,
    },
}

impl DeclinedRequestResponse {
    fn from_approval(
        settings: &LibrarySettings,
        written: PersonRequestWrite,
        applied: Option<AppliedKnowledgeVersion>,
    ) -> Result<Self, ApiProblem> {
        Ok(Self::Full {
            outcome: WriteOutcome::Done,
            say: rule_words(settings, &written.request).map(str::to_owned),
            request: Box::new(written.request.try_into()?),
            removed: written.removed,
            applied: applied.map(Into::into),
        })
    }
}

async fn prepare_submission<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    path_space: &str,
    request: &mut SubmitRequest,
    key: Option<IdempotencyKey>,
) -> Result<(String, Vec<Uuid>, Vec<PersonRequestContent>), ApiProblem> {
    let contents = request
        .proposals
        .iter()
        .cloned()
        .map(PersonRequestContent::try_from)
        .collect::<Result<Vec<_>, _>>()?;
    if contents.is_empty() {
        return Err(lorebay_core::PersonRequestError::EmptyBatch.into());
    }
    let space = if key.is_some() {
        read_space(state.library(), caller, path_space).await?.id
    } else {
        path_space.to_owned()
    };
    if key.is_some()
        && let Some(task) = &request.task_id
    {
        let read = read_task(state.library(), caller, &space, task.expose(), None).await?;
        request.task_id = Some(read.task.task_id);
    }
    let mut ids = Vec::new();
    if key.is_some() {
        ids.push(Uuid::parse_str(&space).map_err(anyhow::Error::from)?);
        if let Some(task) = &request.task_id {
            ids.push(
                decode_task_id(task.expose())
                    .ok_or_else(|| anyhow::anyhow!("Invalid task identity"))?,
            );
        }
    }
    Ok((space, ids, contents))
}

impl TryFrom<ReviseRequest> for PersonRequestRevision {
    type Error = ApiProblem;
    fn try_from(request: ReviseRequest) -> Result<Self, Self::Error> {
        let changes = if request.path.is_none()
            && request.name.is_none()
            && request.summary.is_none()
            && request.content.is_none()
            && request.rule.is_none()
        {
            None
        } else {
            Some(KnowledgeChanges::new(
                request.path,
                request.name.into(),
                request.summary,
                request.content,
                request.rule,
            )?)
        };
        Ok(Self {
            goal: (request.proposal_id.is_empty() || !request.goal.is_empty())
                .then_some(request.goal.clone()),
            proposal_id: request.proposal_id,
            changes,
            rationale: request.rationale,
        })
    }
}

impl RejectRequest {
    fn rejection(&self) -> Result<PersonRequestRejection, ApiProblem> {
        let reason = self
            .reason
            .as_deref()
            .map(DeclineReason::try_from)
            .transpose()?;
        if reason == Some(DeclineReason::Duplicate) && self.duplicate_of.is_none() {
            let detail = message!(messages, "web-api-validation-failed-duplicate-of-required");
            return Err(ApiProblem::invalid("duplicate_of", "required", detail));
        }
        let duplicate = self
            .duplicate_of
            .clone()
            .map(KnowledgeTarget::from_reference)
            .transpose()
            .map_err(|_| PersonRequestError::InvalidDuplicateOf)?;
        PersonRequestRejection::new(self.hash.clone(), reason, duplicate, self.text.clone())
            .map(|mut rejection| {
                rejection.quote = self.quote.clone();
                rejection
            })
            .map_err(ApiProblem::from)
    }
}

fn revision_outcome(
    revised: RevisedPersonRequest,
) -> Result<(RevisedPersonRequest, RecordedOutcome), ApiProblem> {
    let outcome = RecordedOutcome {
        status: 201_u16,
        result_ids: vec![
            Uuid::parse_str(if revised.proposal_id.is_empty() {
                &revised.person_request.details.id
            } else {
                &revised.proposal_id
            })
            .map_err(anyhow::Error::from)?,
        ],
        erasure_entry_id: None,
    };
    Ok::<_, ApiProblem>((revised, outcome))
}

async fn replay_revision<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    outcome: RecordedOutcome,
    proposal_id: String,
) -> Result<RevisedResponse, ApiProblem> {
    let id = outcome.result_ids[0].to_string();
    let request = if proposal_id.is_empty() {
        lorebay_core::read_person_request_by_id(state.library(), caller, &id)
            .await?
            .0
    } else {
        read_person_request_by_proposal_id(state.library(), caller, &id)
            .await?
            .0
    };
    RevisedResponse::replayed(state.library(), caller, request, proposal_id).await
}
