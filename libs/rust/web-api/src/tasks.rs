use lorebay_core::RequestSizes;
use lorebay_core::{
    NotMe, NotMeTaskInput, NotMeTaskOutcome, RequestRead, not_me_task as core_not_me_task,
    read_task_take_back,
};
use lorebay_http::apply_body_limit;
use std::fmt::{self, Formatter};

use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, FromRequestParts, Request, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Extension, Json, Router};
use lorebay_core::{
    AcceptTaskInput, AgentCheckpointPreview, AgentFile, AgentFileRole, AgentIdentity, AgentMark,
    AgentMembershipError, Caller, CancelTaskInput, Checkpoint, CheckpointAdded, CheckpointLack,
    CheckpointResult, CheckpointResultAdded, CheckpointSteps, ConfidenceLevel, ConnectStep,
    CreatedTask, DecisionInput, DecisionItem, DeclineTaskInput, FileAdder, HistoryPageInput,
    JoinPromptRequest, KnowledgeProposalVendor, LatestCheckpoint, NamespaceTaskSummary,
    NewCheckpoint, NewTask, NewerFile, NotePassage, NotePassageInput, OpenNote, OpenNoteInput,
    OpenNoteKind, PageArgument, PageOptions, ParentTask, PersonRef, RemoveTaskBlockerInput,
    RemovedBlocker, RequestRelay, ResultConfidence, ResultDeliverable, ResultDeliverableTombstone,
    ResultSection, ReturnTaskInput, ReviewTaskInput, ReviewTaskResult, ReviewerRef,
    SpaceAccessError, SpaceIdentity, StepUpWait, TargetKind, TaskAccessError, TaskCancelCode,
    TaskCancelReason, TaskCancellation, TaskChanges, TaskClaim, TaskDeclineReason, TaskEnding,
    TaskError, TaskFailure, TaskFailureInput, TaskFailureSource, TaskFilters, TaskFinishInput,
    TaskFlag, TaskGoal, TaskGoalChange, TaskGroup, TaskGroupPage, TaskGroupQuery, TaskGroups,
    TaskHistory, TaskInclude, TaskIncludeRequest, TaskKeyword, TaskKnowledgeLink, TaskLink,
    TaskListPrompt, TaskListPromptAgent, TaskNote, TaskOffer, TaskOffering, TaskOutlineInput,
    TaskOutlineTextInput, TaskRead, TaskReason, TaskResult, TaskResultDraft, TaskResultInput,
    TaskResultVersion, TaskReturnTag, TaskReviewState, TaskState, TaskSummary, TaskTarget,
    TaskTextError, TaskTitle, TaskVerdict, TaskVerdictOutcome, TaskVerdictPerson,
    TaskWaitingPerson, TaskWrite, TenantError, TombstoneDeliverableRole, VerifiedActorKind,
    VerifiedAgentOutcome, VerifiedItem, VerifiedItemInput, VerifiedItemState, VerifiedOutcome,
    VerifyTaskInput, VerifyTaskResult, accept_task, add_checkpoint, cancel_task, change_task,
    claim_task, create_task, decline_task, decode_task_id, encode_task_id, finish_task,
    get_space_join_prompt_for_tool, goals_to_file_under, list_namespace_tasks, list_task_groups,
    plan_task, read_checkpoint, read_review_outcome, read_task, read_task_by_id, read_task_history,
    read_task_outline, read_task_outline_text, read_task_verdict, read_verified_item,
    record_task_opening_if_needed, remove_task_blocker, resolve_result_passages,
    resolve_verified_item_id, return_task as core_return_task, review_task, take_over_task,
    verify_task,
};
use lorebay_core::{
    ActorChannel, WebTaskGroup, WebTaskGroupQuery, WebTaskGroups, list_web_task_groups,
};
use lorebay_core::{
    CallTarget, ToolNaming, WriteCall, WriteOperation, Written, find_repeat, write_once,
    write_once_or_refuse,
};
use lorebay_http::WriteOutcome;
use lorebay_http::WriteResult;
use lorebay_http::{
    ApiTime, HttpLimits, Page, PageQuery, ProblemResponse, RequestLanguage, malformed,
    missing_content_type, payload_too_large, present, unsupported_media_type, validation_failed,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_messages::Locale;
use lorebay_messages::{Value as MessageValue, message};
use lorebay_problem::{InvalidField, ProblemDocument};
use lorebay_types::Secret;
use serde::de::value::{MapAccessDeserializer, SeqAccessDeserializer};
use serde::de::{Error as DeError, MapAccess, SeqAccess, Unexpected, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Number, Value};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller, opening_id};
use crate::files::{LinkRecordResponse, SpaceFileResponse};
use crate::goals::rounds::RoundUsedRequest;
use crate::idempotency::{keep_refusal, keyed_write, recorded_refusal_status, resolve_write_space};
use crate::messages;
use crate::pagination::{api_items, api_page, page_argument, page_options};
use crate::person_requests::{PersonRequestResponse, WaitingApprovalResponse};
use crate::problems::{ApiProblem, text_problem};
use crate::spaces::join_prompt_language;
use crate::spaces::{AgentIdentityResponse, SpacePath};
use crate::task_outline::{OutlineOrderParam, TaskOutlineAnswer};
use crate::times::{api_time, optional_time};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceTaskSummaryResponse {
    space: TaskSpaceResponse,
    #[serde(flatten)]
    summary: TaskSummaryResponse,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateTaskRequest {
    title: String,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    parent: Option<String>,
    /// A goal's key or ID in this space; omitted for Unfiled. Not with `parent`: a planned task takes its parent's goal.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    goal: Option<String>,
    /// One line saying what a planned task is for, at most 4,000 characters by default; a server may set another. Only with `parent`.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    brief: Option<String>,
    /// Keys or IDs, in this space, of the tasks a planned task is blocked by, up to 100 unless the server sets another number. Only with `parent`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    blocked_by: Vec<String>,
    /// Paths or IDs of the Knowledge entries a planned task links, up to 100 unless the server sets another number. Only with `parent`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    knowledge: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskLinkResponse {
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    state: ApiTaskState,
    /// Present when the linked task is working without recent writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    quiet: Option<bool>,
    /// A blocker's holder or else planner; a sub-task's current or last holder, null while Planned.
    #[schema(required = true)]
    agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_sponsor: Option<PersonRef>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RemovedBlockerResponse {
    task: TaskLinkResponse,
    by: TaskWaitingPersonResponse,
    at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskKnowledgeResponse {
    id: String,
    path: String,
    #[schema(required = true)]
    short_link: Option<String>,
    /// Whether the entry was removed; only a person is given a removed entry.
    removed: bool,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddCheckpointRequest {
    /// Optional cumulative spending on this task's goal.
    #[builder(default = None)]
    spend: Option<lorebay_core::SpendInput>,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    headline: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    steps: Option<CheckpointStepsRequest>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    result: Option<TaskResultRequest>,
    /// Submitted result versions from tasks the caller planned under this task's goal.
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    used: Vec<RoundUsedRequest>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CheckpointStepsRequest {
    done: i64,
    of: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointStepsResponse {
    done: i64,
    of: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct LatestCheckpointResponse {
    headline: String,
    at: ApiTime,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiConfidenceLevel {
    High,
    Low,
    Medium,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiOpenNoteKind {
    #[default]
    Note,
    WatchFor,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "Result sections follow the contract order."
)]
pub(crate) enum ApiResultSection {
    Headline,
    Deliverables,
    Decisions,
    Verified,
    Open,
    Next,
    Confidence,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DecisionRequest {
    choice: String,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    alternatives_ruled_out: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    dead_ends: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct OpenNoteRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    kind: Option<ApiOpenNoteKind>,
    text: String,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    if_happens: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    passage: Option<NotePassageRequest>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct NotePassageRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    file: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    version: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    lines: Option<PassageLinesRequest>,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    quote: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct PassageLinesRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    start: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    end: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ResultConfidenceRequest {
    level: ApiConfidenceLevel,
    reason: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct TaskResultRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    headline: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    decisions: Option<Vec<DecisionRequest>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    verified: Option<Vec<VerifiedItemRequest>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    open: Option<Vec<OpenNoteRequest>>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    next: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    confidence: Option<ResultConfidenceRequest>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiVerifiedAgentOutcome {
    Fail,
    NotRun,
    Pass,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiVerifiedItemState {
    Checked,
    ClaimedPass,
    Failed,
    NotRun,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiVerifiedActorKind {
    Agent,
    Person,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifiedItemRequest {
    what: String,
    outcome: ApiVerifiedAgentOutcome,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    evidence: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct VerifyTaskRequest {
    pass: bool,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    evidence: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    note: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false, minimum = 1)]
    version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerifyTaskPath {
    pub(crate) space: String,
    pub(crate) task: Secret<String>,
    pub(crate) item: String,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeTaskRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    title: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    result: Option<TaskResultRequest>,
    /// A goal's key or ID in this space, or `unfiled` to remove the task's goal.
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    goal: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct FinishTaskRequest {
    /// Optional cumulative spending on this task's goal.
    #[builder(default = None)]
    spend: Option<lorebay_core::SpendInput>,
    state: String,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    reason: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    tried: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    needs: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    next: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    result: Option<TaskResultRequest>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    review: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    reviewer: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReviewTaskRequest {
    /// Person ID or username. Leave it out to rotate among outside space leads.
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    reviewer: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AcceptTaskRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    version: Option<i64>,
    #[serde(default)]
    review_revision: Option<i64>,
    #[serde(default)]
    quote: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ReturnTaskRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    version: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    reason: Option<String>,
    #[serde(default)]
    #[schema(value_type = Option<ApiTaskReturnTag>)]
    tag: Option<String>,
    #[serde(default)]
    review_revision: Option<i64>,
    #[serde(default)]
    quote: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DeclineTaskRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    version: Option<i64>,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false, value_type = ApiTaskDeclineReason)]
    reason: Option<String>,
    #[serde(default)]
    of: Option<String>,
    #[serde(default)]
    review_revision: Option<i64>,
    #[serde(default)]
    quote: Option<String>,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiTaskCancelCode {
    Duplicate,
    NotNeeded,
    Stopped,
    WontDo,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AgentCancelReasonRequest {
    #[serde(
        default,
        deserialize_with = "present_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(required = true, nullable = false, value_type = ApiTaskCancelCode)]
    code: Option<Value>,
    #[serde(
        default,
        deserialize_with = "present_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(required = true, nullable = false, value_type = String)]
    words: Option<Value>,
    #[serde(
        default,
        deserialize_with = "present_non_null",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false, value_type = Option<String>)]
    of: Option<Value>,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum CancelReasonSchema {
    Agent(AgentCancelReasonRequest),
    Person(String),
}

#[derive(Clone, Debug, Serialize)]
#[serde(untagged)]
pub(crate) enum CancelReasonInput {
    Agent(AgentCancelReasonRequest),
    Other(Value),
    Person(String),
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CancelTaskRequest {
    #[serde(default)]
    confirm: bool,
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, inline, value_type = CancelReasonSchema)]
    reason: Option<CancelReasonInput>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    side_effects: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskPath {
    pub(crate) space: String,
    pub(crate) task: Secret<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RemoveTaskBlockerPath {
    pub(crate) space: String,
    pub(crate) task: Secret<String>,
    pub(crate) blocker: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NamespaceTaskPath {
    task: Secret<String>,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListTasksQuery {
    /// A person's ID or username.
    person: Option<String>,
    agent: Option<String>,
    /// A goal's key or ID, or `unfiled`.
    goal: Option<String>,
    state: Option<String>,
    /// Selects the calling agent's Working and Waiting tasks, or those of the calling person's agents.
    #[param(required = false)]
    #[serde(default)]
    own: bool,
    #[param(required = false)]
    #[serde(default)]
    claimable: bool,
    keyword: Option<String>,
    /// The group to read. Omit both `group` and `cursor` to read the first page
    /// of each group. Send only `cursor` to continue the group it encodes.
    group: Option<String>,
    /// Leaves `prompt` out.
    #[param(required = false)]
    #[serde(default)]
    without_prompt: bool,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReadTaskQuery {
    /// Adds `outline`. An agent gets the task's newest checkpoints that fit in 20,000 characters
    /// unless the server sets another, and `limit` and `cursor` don't apply; a person gets a page,
    /// oldest first.
    #[serde(default)]
    include_outline: bool,
    #[serde(default)]
    include_results: bool,
    /// The opening's UUIDv7, which the web sends once a failed task is on screen.
    opening: Option<String>,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiAgentFileRole {
    Requested,
    Supporting,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiTaskFailureSource {
    Agent,
    Rule,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiTaskReviewState {
    Accepted,
    ChangesRequested,
    Declined,
    Unreviewed,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiTaskReturnTag {
    HasErrors,
    Incomplete,
    NeedsEvidence,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiTaskDeclineReason {
    Duplicate,
    NotNeeded,
    WrongApproach,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskVerdictPersonResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskVerdictResponse {
    id: String,
    sequence: i64,
    version: i64,
    verdict: ApiTaskReviewState,
    by: TaskVerdictPersonResponse,
    at: ApiTime,
    channel: String,
    #[schema(required = true)]
    channel_code: Option<String>,
    channel_values: serde_json::Map<String, Value>,
    own_party: bool,
    words: String,
    #[schema(required = true)]
    reason: Option<String>,
    #[schema(required = true)]
    tag: Option<ApiTaskReturnTag>,
    #[schema(required = true)]
    decline_reason: Option<ApiTaskDeclineReason>,
    #[schema(required = true)]
    decline_of: Option<ParentTaskResponse>,
    #[schema(required = true)]
    relay: Option<RequestRelay>,
    #[schema(required = true)]
    voided_by: Option<TaskVerdictPersonResponse>,
    #[schema(required = true)]
    not_me: Option<NotMe>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerdictTaskResponse {
    outcome: WriteOutcome,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    version: i64,
    review: ApiTaskReviewState,
    review_words: String,
    review_revision: i64,
    verdict: TaskVerdictResponse,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    say: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskTakenBackResponse {
    outcome: WriteOutcome,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    decision: String,
    version: i64,
    review: ApiTaskReviewState,
    review_words: String,
    review_revision: i64,
    verdicts: Vec<TaskVerdictResponse>,
}

impl TryFrom<NotMeTaskOutcome> for TaskTakenBackResponse {
    type Error = ApiProblem;

    fn try_from(outcome: NotMeTaskOutcome) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .outcome(WriteOutcome::Done)
            .task_id(outcome.task_id)
            .key(outcome.key)
            .short_link(outcome.short_link)
            .title(outcome.title)
            .decision(outcome.decision)
            .version(outcome.version)
            .review(outcome.review)
            .review_words(outcome.review_words)
            .review_revision(outcome.review_revision)
            .verdicts(api_items(outcome.verdicts)?)
            .build())
    }
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiTaskState {
    Canceled,
    Done,
    Failed,
    Planned,
    Waiting,
    Working,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiTombstoneDeliverableRole {
    Link,
    Requested,
    Supporting,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NewerFileResponse {
    file_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    name: String,
    made_at: ApiTime,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    added_by: Option<FileAdder>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DeliverableTombstoneResponse {
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    name: String,
    role: ApiTombstoneDeliverableRole,
    tombstone: String,
    tombstone_code: String,
    tombstone_values: serde_json::Map<String, serde_json::Value>,
    #[schema(required = true)]
    newer: Option<Box<NewerFileResponse>>,
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum DeliverableResponse {
    File(Box<SpaceFileResponse>),
    Tombstone(DeliverableTombstoneResponse),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DecisionResponse {
    choice: String,
    #[schema(required = true)]
    reason: Option<String>,
    #[schema(required = true)]
    alternatives_ruled_out: Option<String>,
    #[schema(required = true)]
    dead_ends: Option<String>,
    #[schema(required = true)]
    checkpoint: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct OpenNoteResponse {
    kind: ApiOpenNoteKind,
    text: String,
    #[schema(required = true)]
    if_happens: Option<String>,
    #[schema(required = true)]
    checkpoint: Option<String>,
    #[schema(required = true)]
    passage: Option<NotePassageResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct NotePassageResponse {
    file: PassageFileResponse,
    version: u64,
    lines: PassageLinesResponse,
    quote: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PassageFileResponse {
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PassageLinesResponse {
    start: u64,
    end: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ResultConfidenceResponse {
    level: ApiConfidenceLevel,
    reason: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultResponse {
    #[schema(required = true)]
    headline: Option<String>,
    deliverables: Vec<DeliverableResponse>,
    decisions: Vec<DecisionResponse>,
    verified: Vec<VerifiedItemResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    verified_count: Option<String>,
    open: Vec<OpenNoteResponse>,
    #[schema(required = true)]
    next: Option<String>,
    #[schema(required = true)]
    confidence: Option<ResultConfidenceResponse>,
    empty_sections: Vec<ApiResultSection>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerifiedActorResponse {
    kind: ApiVerifiedActorKind,
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    sponsor: Option<PersonRef>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerifiedOutcomeResponse {
    id: String,
    pass: bool,
    by: VerifiedActorResponse,
    #[schema(required = true)]
    evidence: Option<String>,
    #[schema(required = true)]
    note: Option<String>,
    at: ApiTime,
    independent: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerifiedItemResponse {
    id: String,
    key: String,
    what: String,
    outcome: ApiVerifiedAgentOutcome,
    #[schema(required = true)]
    evidence: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    evidence_file_key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    evidence_tombstone: Option<DeliverableTombstoneResponse>,
    #[schema(required = true)]
    checkpoint: Option<String>,
    state: ApiVerifiedItemState,
    state_line: String,
    outcomes: Vec<VerifiedOutcomeResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VerifyTaskResponse {
    outcome: WriteOutcome,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    version: i64,
    verified_count: String,
    item: VerifiedItemResponse,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskFailureResponse {
    reason: String,
    #[schema(required = true)]
    reason_code: Option<String>,
    #[schema(required = true)]
    reason_values: Option<serde_json::Value>,
    source: ApiTaskFailureSource,
    #[schema(required = true)]
    tried: Option<String>,
    #[schema(required = true)]
    needs: Option<String>,
    #[schema(required = true)]
    next: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskCancelReasonResponse {
    code: ApiTaskCancelCode,
    words: String,
    #[schema(required = true)]
    of: Option<ParentTaskResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreatedTaskResponse {
    claim: Option<TaskClaimResponse>,
    outcome: WriteOutcome,
    #[schema(required = true)]
    parent: Option<ParentTaskResponse>,
    #[schema(required = true)]
    goal: Option<TaskGoalResponse>,
    title: String,
    key: String,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    #[schema(required = true)]
    short_link: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
    /// Active goals this unfiled started task could be filed under; omitted otherwise.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    goals_to_file_under: Vec<TaskGoalResponse>,
    /// True when more active goals exist beyond `goals_to_file_under`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    more_goals: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskGoalResponse {
    /// The goal's ID.
    #[schema(value_type = String, format = "uuid")]
    id: Uuid,
    /// The goal's space-local key.
    key: String,
    /// The goal's current title.
    title: String,
}

impl From<TaskGoal> for TaskGoalResponse {
    fn from(goal: TaskGoal) -> Self {
        Self {
            id: goal.id,
            key: goal.key,
            title: goal.title,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ParentTaskResponse {
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
}

impl From<ParentTask> for ParentTaskResponse {
    fn from(parent: ParentTask) -> Self {
        Self {
            task_id: parent.task_id,
            key: parent.key,
            short_link: parent.short_link,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskClaimResponse {
    lapses_at: ApiTime,
    lapsed: bool,
}

impl TryFrom<TaskClaim> for TaskClaimResponse {
    type Error = ApiProblem;
    fn try_from(claim: TaskClaim) -> Result<Self, Self::Error> {
        Ok(Self {
            lapses_at: api_time(claim.lapses_at)?,
            lapsed: claim.lapsed,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskSummaryResponse {
    claim: Option<TaskClaimResponse>,
    /// Derived task flags; single-task flags such as `not_started` and `agent_silent` never appear in lists.
    flags: Vec<TaskFlag>,
    #[schema(required = true)]
    parent: Option<ParentTaskResponse>,
    #[schema(required = true)]
    goal: Option<TaskGoalResponse>,
    key: String,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    state: ApiTaskState,
    attempt: i64,
    #[schema(required = true)]
    review: Option<ApiTaskReviewState>,
    #[schema(required = true)]
    review_words: Option<String>,
    #[schema(required = true)]
    review_reason: Option<String>,
    #[schema(required = true)]
    review_revision: Option<i64>,
    #[schema(required = true)]
    review_request: Option<RequestRead<TaskWaitingRequestResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    waiting_request: Option<RequestRead<TaskWaitingRequestResponse>>,
    person: String,
    person_id: String,
    /// Present only when the task's person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    person_former: bool,
    #[schema(required = true)]
    agent_id: Option<String>,
    agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_sponsor: Option<PersonRef>,
    #[schema(required = true)]
    holder_id: Option<String>,
    holder: Option<String>,
    #[schema(required = true)]
    state_reason: Option<String>,
    #[schema(required = true)]
    state_reason_code: Option<String>,
    #[schema(required = true)]
    state_reason_values: Option<serde_json::Value>,
    #[schema(required = true)]
    planner: Option<String>,
    #[schema(required = true)]
    planner_agent_id: Option<String>,
    planner_agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    planner_agent_vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    planner_agent_sponsor: Option<PersonRef>,
    last_activity_at: ApiTime,
    #[schema(required = true)]
    latest_checkpoint: Option<LatestCheckpointResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SpaceTaskSummaryResponse {
    #[serde(flatten)]
    summary: TaskSummaryResponse,
    /// Null for a Done task past the Done window.
    #[schema(required = true)]
    group: Option<&'static str>,
    /// When the task entered its state.
    state_changed_at: ApiTime,
}

/// The sole eligible connected writing agent named by a copy prompt.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskListPromptAgentResponse {
    id: String,
    name: String,
}

/// The action the Tasks list offers its reader for starting work in the space.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub(crate) enum TaskListPromptResponse {
    Connect {
        /// The message to paste into Claude Code, Codex or Antigravity, for the reader's connected
        /// tool, else the one they last named, or null.
        #[schema(required = true)]
        connect_message: Option<String>,
        /// The step that connects the tool the reader last named, while none is connected, or null.
        #[schema(required = true)]
        connect_step: Option<String>,
        /// The reader's most recently used live tool, or null.
        #[schema(required = true)]
        connected_tool: Option<String>,
        /// The space's join prompt for a live tool, or null.
        #[schema(required = true)]
        join_prompt: Option<String>,
        label: String,
    },
    Copy {
        /// The sole eligible agent, or null when there are several.
        #[schema(required = true)]
        agent: Option<TaskListPromptAgentResponse>,
        label: String,
        text: String,
    },
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskGroupsResponse {
    space: Option<TaskSpaceResponse>,
    /// Tasks in group order, up to the page limit in each group.
    items: Vec<SpaceTaskSummaryResponse>,
    /// The next page of a group read, or null.
    #[schema(required = true)]
    next_cursor: Option<String>,
    /// Present on the first read only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    groups: Option<Vec<TaskGroupResponse>>,
    /// The prompt or connect action for a non-Viewer person reader in an active space.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    prompt: Option<TaskListPromptResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskGroupResponse {
    /// The group by whose move it is.
    group: &'static str,
    /// The number of tasks in the group that match the filters.
    count: u64,
    /// The next page of this group, or null at the end.
    #[schema(required = true)]
    next_cursor: Option<String>,
    /// Whether `needs_a_look` includes at least one failed task matching the filters.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    #[builder(default = None)]
    has_failed: Option<bool>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskSpaceResponse {
    id: String,
    slug: String,
    name: String,
    state: String,
    archived_by: Option<String>,
    archived_at: Option<ApiTime>,
    #[schema(required = true)]
    hold: Option<lorebay_core::SpaceHold>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskOfferPersonResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskOfferResponse {
    request_id: String,
    key: String,
    to: TaskOfferPersonResponse,
    taken: bool,
}

impl From<TaskOffer> for TaskOfferResponse {
    fn from(offer: TaskOffer) -> Self {
        let TaskWaitingPerson { id, name, .. } = offer.to;
        Self {
            request_id: offer.request_id,
            key: offer.key,
            to: TaskOfferPersonResponse { id, name },
            taken: offer.taken,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TaskOfferingResponse {
    ByAgent,
    ByHand,
}

impl From<TaskOffering> for TaskOfferingResponse {
    fn from(offering: TaskOffering) -> Self {
        match offering {
            TaskOffering::ByAgent => Self::ByAgent,
            TaskOffering::ByHand => Self::ByHand,
        }
    }
}

#[derive(Clone, Debug, Default, Deserialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ClaimTaskRequest {
    #[serde(default)]
    #[builder(default = false)]
    take_over: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResponse {
    suggestions: Vec<RequestRead<lorebay_core::Suggestion>>,
    waiting_requests: Vec<RequestRead<TaskWaitingRequestResponse>>,
    /// True for the sponsor when the task's agent signs in only for private chats.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    hears_next_chat: Option<bool>,
    /// Whether the Done task's agent can still rework it, on browser reads.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_active: Option<bool>,
    /// Whether the Done task's sponsor can still write in the space, on browser reads.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    sponsor_can_rework: Option<bool>,
    #[schema(required = true)]
    offer: Option<RequestRead<TaskOfferResponse>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    offering: Option<TaskOfferingResponse>,
    space: TaskSpaceResponse,
    #[serde(flatten)]
    summary: SpaceTaskSummaryResponse,
    /// Every checkpoint of the task, not only the outline page.
    checkpoint_count: u64,
    #[schema(required = true)]
    state_changed_by: Option<String>,
    #[schema(required = true)]
    state_changed_agent_id: Option<String>,
    state_changed_agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    state_changed_agent_vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    state_changed_agent_sponsor: Option<PersonRef>,
    #[schema(required = true)]
    result: Option<TaskResultResponse>,
    #[schema(required = true)]
    stepped_in: Option<SteppedInResponse>,
    result_version: i64,
    verdicts: Vec<TaskVerdictResponse>,
    #[schema(required = true)]
    used_by: Option<TaskConsumerResponse>,
    #[schema(required = true)]
    return_reason: Option<String>,
    #[schema(required = true)]
    return_tag: Option<ApiTaskReturnTag>,
    #[schema(required = true)]
    failure: Option<TaskFailureResponse>,
    #[schema(required = true)]
    cancel_reason: Option<TaskCancelReasonResponse>,
    #[schema(required = true)]
    side_effects: Option<String>,
    created_at: ApiTime,
    #[schema(required = true)]
    started_at: Option<ApiTime>,
    #[schema(required = true)]
    ended_at: Option<ApiTime>,
    #[schema(required = true)]
    brief: Option<String>,
    blocked_by: Vec<TaskLinkResponse>,
    blocks: Vec<TaskLinkResponse>,
    #[builder(default = Vec::new())]
    blockers_removed: Vec<RemovedBlockerResponse>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    subtasks: Vec<TaskLinkResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    more_subtasks: Option<String>,
    knowledge: Vec<TaskKnowledgeResponse>,
    files: Vec<AgentFileResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    outline: Option<TaskOutlineIncludeResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    results: Option<Page<TaskResultVersionResponse>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SteppedInResponse {
    suggestions: Vec<RequestRead<lorebay_core::Suggestion>>,
    answers: Vec<RequestRead<lorebay_core::SteppedInAnswer>>,
}

impl From<lorebay_core::SteppedIn> for SteppedInResponse {
    fn from(value: lorebay_core::SteppedIn) -> Self {
        Self {
            suggestions: value.suggestions,
            answers: value.answers,
        }
    }
}

/// A person's page of checkpoints, oldest first, or an agent's preview, newest first.
#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum TaskOutlineIncludeResponse {
    Page(Page<CheckpointResponse>),
    Preview(AgentCheckpointPreviewResponse),
}

/// A task's newest checkpoints, newest first, as many as fit in 20,000 characters unless the server
/// sets another.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentCheckpointPreviewResponse {
    items: Vec<CheckpointResponse>,
    /// The number left out.
    omitted: u64,
    /// Present when the newest checkpoint's body is cut to fit, and says how to read it whole.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    body_cut: Option<String>,
}

/// A page of a task's checkpoints, oldest first.
#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskHistoryResponse {
    items: Vec<CheckpointResponse>,
    /// The task's total checkpoints, on every page.
    count: u64,
    /// The cursor to send for the next page, or null on the last page.
    #[schema(required = true)]
    next_cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointResultAddedResponse {
    decisions: Vec<i64>,
    verified: Vec<String>,
    open: Vec<i64>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointResultResponse {
    result: TaskResultResponse,
    added: CheckpointResultAddedResponse,
    notes_since: u64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointLackResponse {
    section: ApiResultSection,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointResponse {
    id: String,
    at: ApiTime,
    agent: AgentIdentityResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_sponsor: Option<PersonRef>,
    headline: String,
    #[schema(required = true)]
    body: Option<String>,
    #[schema(required = true)]
    steps: Option<CheckpointStepsResponse>,
    chapter: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    result: Option<CheckpointResultResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointAddedResponse {
    outcome: WriteOutcome,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    checkpoint: CheckpointResponse,
    lacks: Vec<CheckpointLackResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    next: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
    /// Public IDs of source tasks, in first-seen order.
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    used_task_ids: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultVersionResponse {
    version: i64,
    result: TaskResultResponse,
    person: String,
    person_id: String,
    agent_id: String,
    agent_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_vendor: Option<KnowledgeProposalVendor>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    agent_sponsor: Option<PersonRef>,
    created_at: ApiTime,
    review: ApiTaskReviewState,
    review_words: String,
    review_revision: i64,
    #[schema(required = true)]
    used_by: Option<AgentIdentityResponse>,
    verdicts: Vec<TaskVerdictResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileResponse {
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    added_by: Option<FileAdder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    role: Option<ApiAgentFileRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scanned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    version_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    state: Option<ApiFileVersionState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    link: Option<LinkRecordResponse>,
    created_at: ApiTime,
    completed_at: ApiTime,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ApiFileVersionState {
    Canceled,
    Declined,
    Draft,
    Final,
    Superseded,
}

impl From<lorebay_core::FileVersionState> for ApiFileVersionState {
    fn from(state: lorebay_core::FileVersionState) -> Self {
        match state {
            lorebay_core::FileVersionState::Canceled => Self::Canceled,
            lorebay_core::FileVersionState::Declined => Self::Declined,
            lorebay_core::FileVersionState::Draft => Self::Draft,
            lorebay_core::FileVersionState::Final => Self::Final,
            lorebay_core::FileVersionState::Superseded => Self::Superseded,
        }
    }
}

impl From<AgentFileRole> for ApiAgentFileRole {
    fn from(role: AgentFileRole) -> Self {
        match role {
            AgentFileRole::Requested => Self::Requested,
            AgentFileRole::Supporting => Self::Supporting,
        }
    }
}

impl From<TaskReviewState> for ApiTaskReviewState {
    fn from(state: TaskReviewState) -> Self {
        match state {
            TaskReviewState::Accepted => Self::Accepted,
            TaskReviewState::ChangesRequested => Self::ChangesRequested,
            TaskReviewState::Declined => Self::Declined,
            TaskReviewState::Unreviewed => Self::Unreviewed,
        }
    }
}

impl From<TaskReturnTag> for ApiTaskReturnTag {
    fn from(tag: TaskReturnTag) -> Self {
        match tag {
            TaskReturnTag::HasErrors => Self::HasErrors,
            TaskReturnTag::Incomplete => Self::Incomplete,
            TaskReturnTag::NeedsEvidence => Self::NeedsEvidence,
        }
    }
}

impl From<TaskDeclineReason> for ApiTaskDeclineReason {
    fn from(reason: TaskDeclineReason) -> Self {
        match reason {
            TaskDeclineReason::Duplicate => Self::Duplicate,
            TaskDeclineReason::NotNeeded => Self::NotNeeded,
            TaskDeclineReason::WrongApproach => Self::WrongApproach,
        }
    }
}

impl From<TaskVerdictPerson> for TaskVerdictPersonResponse {
    fn from(person: TaskVerdictPerson) -> Self {
        Self::builder().id(person.id).name(person.name).build()
    }
}

impl TryFrom<TaskVerdict> for TaskVerdictResponse {
    type Error = ApiProblem;

    fn try_from(verdict: TaskVerdict) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(verdict.id)
            .sequence(verdict.sequence)
            .version(verdict.version)
            .verdict(verdict.verdict)
            .by(verdict.by)
            .at(api_time(verdict.at)?)
            .channel(verdict.channel)
            .channel_code(verdict.channel_code)
            .channel_values(verdict.channel_values)
            .own_party(verdict.own_party)
            .words(verdict.words)
            .reason(verdict.reason)
            .tag(verdict.tag.map(Into::into))
            .decline_reason(verdict.decline_reason.map(Into::into))
            .decline_of(verdict.decline_of.map(Into::into))
            .relay(verdict.relay)
            .voided_by(verdict.voided_by.map(Into::into))
            .not_me(verdict.not_me)
            .build())
    }
}

impl TryFrom<TaskVerdictOutcome> for VerdictTaskResponse {
    type Error = ApiProblem;

    fn try_from(outcome: TaskVerdictOutcome) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .outcome(WriteOutcome::Done)
            .task_id(outcome.task_id)
            .key(outcome.key)
            .short_link(outcome.short_link)
            .title(outcome.title)
            .version(outcome.version)
            .review(outcome.review)
            .review_words(outcome.review_words)
            .review_revision(outcome.review_revision)
            .verdict(TaskVerdictResponse::try_from(outcome.verdict)?)
            .build())
    }
}

impl From<TaskState> for ApiTaskState {
    fn from(state: TaskState) -> Self {
        match state {
            TaskState::Canceled => Self::Canceled,
            TaskState::Done => Self::Done,
            TaskState::Failed => Self::Failed,
            TaskState::Planned => Self::Planned,
            TaskState::Waiting => Self::Waiting,
            TaskState::Working => Self::Working,
        }
    }
}

impl TryFrom<CreateTaskRequest> for TaskTitle {
    type Error = ApiProblem;

    fn try_from(request: CreateTaskRequest) -> Result<Self, Self::Error> {
        Self::try_from(request.title).map_err(|error| text_problem("title", error))
    }
}

impl TryFrom<AddCheckpointRequest> for NewCheckpoint {
    type Error = ApiProblem;

    fn try_from(request: AddCheckpointRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            headline: request
                .headline
                .ok_or_else(|| text_problem("headline", TaskTextError::Empty))?
                .try_into()
                .map_err(|error| text_problem("headline", error))?,
            body: request
                .body
                .map(TryInto::try_into)
                .transpose()
                .map_err(|error| text_problem("body", error))?,
            steps: request
                .steps
                .map(|steps| CheckpointSteps::try_new(steps.done, steps.of))
                .transpose()
                .map_err(ApiProblem::from)?,
            result: request.result.map(TryInto::try_into).transpose()?,
            spend: request.spend,
            used: request.used.into_iter().map(Into::into).collect(),
        })
    }
}

impl From<CheckpointSteps> for CheckpointStepsResponse {
    fn from(steps: CheckpointSteps) -> Self {
        Self {
            done: steps.done(),
            of: steps.of(),
        }
    }
}

impl TryFrom<LatestCheckpoint> for LatestCheckpointResponse {
    type Error = ApiProblem;

    fn try_from(checkpoint: LatestCheckpoint) -> Result<Self, Self::Error> {
        Ok(Self {
            headline: checkpoint.headline,
            at: api_time(checkpoint.at)?,
        })
    }
}

impl From<TaskCancelCode> for ApiTaskCancelCode {
    fn from(code: TaskCancelCode) -> Self {
        match code {
            TaskCancelCode::Duplicate => Self::Duplicate,
            TaskCancelCode::NotNeeded => Self::NotNeeded,
            TaskCancelCode::Stopped => Self::Stopped,
            TaskCancelCode::WontDo => Self::WontDo,
        }
    }
}

impl From<TaskFailureSource> for ApiTaskFailureSource {
    fn from(source: TaskFailureSource) -> Self {
        match source {
            TaskFailureSource::Agent => Self::Agent,
            TaskFailureSource::Rule => Self::Rule,
        }
    }
}

impl From<ApiVerifiedAgentOutcome> for VerifiedAgentOutcome {
    fn from(outcome: ApiVerifiedAgentOutcome) -> Self {
        match outcome {
            ApiVerifiedAgentOutcome::Fail => Self::Fail,
            ApiVerifiedAgentOutcome::NotRun => Self::NotRun,
            ApiVerifiedAgentOutcome::Pass => Self::Pass,
        }
    }
}

impl From<VerifiedAgentOutcome> for ApiVerifiedAgentOutcome {
    fn from(outcome: VerifiedAgentOutcome) -> Self {
        match outcome {
            VerifiedAgentOutcome::Fail => Self::Fail,
            VerifiedAgentOutcome::NotRun => Self::NotRun,
            VerifiedAgentOutcome::Pass => Self::Pass,
        }
    }
}

impl From<VerifiedItemState> for ApiVerifiedItemState {
    fn from(state: VerifiedItemState) -> Self {
        match state {
            VerifiedItemState::Checked => Self::Checked,
            VerifiedItemState::ClaimedPass => Self::ClaimedPass,
            VerifiedItemState::Failed => Self::Failed,
            VerifiedItemState::NotRun => Self::NotRun,
        }
    }
}

impl From<VerifiedActorKind> for ApiVerifiedActorKind {
    fn from(kind: VerifiedActorKind) -> Self {
        match kind {
            VerifiedActorKind::Agent => Self::Agent,
            VerifiedActorKind::Person => Self::Person,
        }
    }
}

impl From<VerifiedItemRequest> for VerifiedItemInput {
    fn from(item: VerifiedItemRequest) -> Self {
        Self::builder()
            .what(item.what)
            .outcome(VerifiedAgentOutcome::from(item.outcome))
            .evidence(item.evidence)
            .build()
    }
}

impl TryFrom<VerifiedOutcome> for VerifiedOutcomeResponse {
    type Error = ApiProblem;

    fn try_from(outcome: VerifiedOutcome) -> Result<Self, Self::Error> {
        let (vendor, sponsor) = mark_fields(outcome.by.mark);
        Ok(Self::builder()
            .id(outcome.id)
            .pass(outcome.pass)
            .by(VerifiedActorResponse::builder()
                .kind(outcome.by.kind)
                .id(outcome.by.id)
                .name(outcome.by.name)
                .vendor(vendor)
                .sponsor(sponsor)
                .build())
            .evidence(outcome.evidence)
            .note(outcome.note)
            .at(api_time(outcome.at)?)
            .independent(outcome.independent)
            .build())
    }
}

impl TryFrom<VerifiedItem> for VerifiedItemResponse {
    type Error = ApiProblem;

    fn try_from(item: VerifiedItem) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(item.id)
            .key(item.key)
            .what(item.what)
            .outcome(item.outcome)
            .evidence(item.evidence)
            .evidence_file_key(item.evidence_file_key)
            .evidence_tombstone(
                item.evidence_tombstone
                    .map(DeliverableTombstoneResponse::try_from)
                    .transpose()?,
            )
            .checkpoint(item.checkpoint)
            .state(item.state)
            .state_line(item.state_line)
            .outcomes(
                item.outcomes
                    .into_iter()
                    .map(VerifiedOutcomeResponse::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
            )
            .build())
    }
}

impl TryFrom<VerifyTaskResult> for VerifyTaskResponse {
    type Error = ApiProblem;

    fn try_from(result: VerifyTaskResult) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .outcome(WriteOutcome::Done)
            .task_id(result.task_id)
            .key(result.key)
            .short_link(result.short_link)
            .title(result.title)
            .version(result.version)
            .verified_count(result.verified_count)
            .item(VerifiedItemResponse::try_from(result.item)?)
            .removed(result.removed)
            .build())
    }
}

impl TryFrom<ReviewTaskResult> for ReviewTaskResponse {
    type Error = ApiProblem;

    fn try_from(result: ReviewTaskResult) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .outcome(WriteOutcome::Done)
            .task_id(result.task_id)
            .person_id(result.person_id)
            .key(result.key)
            .short_link(result.short_link)
            .title(result.title)
            .version(result.version)
            .review(result.review)
            .review_words(result.review_words)
            .review_reason(result.review_reason)
            .request(
                result
                    .request
                    .map(|request| request.try_map(TryInto::try_into))
                    .transpose()?,
            )
            .say(result.say)
            .address(result.address)
            .build())
    }
}

impl From<ApiConfidenceLevel> for ConfidenceLevel {
    fn from(level: ApiConfidenceLevel) -> Self {
        match level {
            ApiConfidenceLevel::High => Self::High,
            ApiConfidenceLevel::Low => Self::Low,
            ApiConfidenceLevel::Medium => Self::Medium,
        }
    }
}

impl From<ConfidenceLevel> for ApiConfidenceLevel {
    fn from(level: ConfidenceLevel) -> Self {
        match level {
            ConfidenceLevel::High => Self::High,
            ConfidenceLevel::Low => Self::Low,
            ConfidenceLevel::Medium => Self::Medium,
        }
    }
}

impl From<ApiOpenNoteKind> for OpenNoteKind {
    fn from(kind: ApiOpenNoteKind) -> Self {
        match kind {
            ApiOpenNoteKind::Note => Self::Note,
            ApiOpenNoteKind::WatchFor => Self::WatchFor,
        }
    }
}

impl From<OpenNoteKind> for ApiOpenNoteKind {
    fn from(kind: OpenNoteKind) -> Self {
        match kind {
            OpenNoteKind::Note => Self::Note,
            OpenNoteKind::WatchFor => Self::WatchFor,
        }
    }
}

impl From<ResultSection> for ApiResultSection {
    fn from(section: ResultSection) -> Self {
        match section {
            ResultSection::Headline => Self::Headline,
            ResultSection::Deliverables => Self::Deliverables,
            ResultSection::Decisions => Self::Decisions,
            ResultSection::Verified => Self::Verified,
            ResultSection::Open => Self::Open,
            ResultSection::Next => Self::Next,
            ResultSection::Confidence => Self::Confidence,
        }
    }
}

impl From<DecisionRequest> for DecisionInput {
    fn from(decision: DecisionRequest) -> Self {
        Self::builder()
            .choice(decision.choice)
            .reason(decision.reason)
            .alternatives_ruled_out(decision.alternatives_ruled_out)
            .dead_ends(decision.dead_ends)
            .build()
    }
}

impl From<DecisionItem> for DecisionResponse {
    fn from(decision: DecisionItem) -> Self {
        Self::builder()
            .choice(decision.choice)
            .reason(decision.reason)
            .alternatives_ruled_out(decision.alternatives_ruled_out)
            .dead_ends(decision.dead_ends)
            .checkpoint(decision.checkpoint)
            .build()
    }
}

impl TryFrom<OpenNoteRequest> for OpenNoteInput {
    type Error = ApiProblem;

    fn try_from(note: OpenNoteRequest) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .kind(note.kind.map(OpenNoteKind::from).unwrap_or_default())
            .text(note.text)
            .if_happens(note.if_happens)
            .passage(note.passage.map(NotePassageInput::try_from).transpose()?)
            .build())
    }
}

impl TryFrom<NotePassageRequest> for NotePassageInput {
    type Error = ApiProblem;

    fn try_from(passage: NotePassageRequest) -> Result<Self, Self::Error> {
        let missing = || {
            ApiProblem::invalid(
                "result.open",
                "required",
                message!(messages, "web-api-validation-failed-passage-members"),
            )
        };
        let file = passage.file.ok_or_else(missing)?;
        let quote = passage.quote.ok_or_else(missing)?;
        let (start, end) = match passage.lines {
            Some(lines) => (
                Some(lines.start.ok_or_else(missing)?),
                Some(lines.end.ok_or_else(missing)?),
            ),
            None => (None, None),
        };
        Ok(Self::builder()
            .file(file)
            .version(passage.version)
            .start(start)
            .end(end)
            .quote(quote)
            .build())
    }
}

impl From<OpenNote> for OpenNoteResponse {
    fn from(note: OpenNote) -> Self {
        Self::builder()
            .kind(note.kind)
            .text(note.text)
            .if_happens(note.if_happens)
            .checkpoint(note.checkpoint)
            .passage(note.passage.map(NotePassageResponse::from))
            .build()
    }
}

impl From<NotePassage> for NotePassageResponse {
    fn from(passage: NotePassage) -> Self {
        Self::builder()
            .file(
                PassageFileResponse::builder()
                    .id(passage.file.id)
                    .key(passage.file.key)
                    .short_link(passage.file.short_link)
                    .name(passage.file.name)
                    .build(),
            )
            .version(passage.version)
            .lines(
                PassageLinesResponse::builder()
                    .start(passage.lines.start)
                    .end(passage.lines.end)
                    .build(),
            )
            .quote(passage.quote)
            .build()
    }
}

impl From<ResultConfidenceRequest> for ResultConfidence {
    fn from(confidence: ResultConfidenceRequest) -> Self {
        Self::builder()
            .level(confidence.level)
            .reason(confidence.reason)
            .build()
    }
}

impl From<ResultConfidence> for ResultConfidenceResponse {
    fn from(confidence: ResultConfidence) -> Self {
        Self::builder()
            .level(confidence.level)
            .reason(confidence.reason)
            .build()
    }
}

impl From<TombstoneDeliverableRole> for ApiTombstoneDeliverableRole {
    fn from(role: TombstoneDeliverableRole) -> Self {
        match role {
            TombstoneDeliverableRole::Link => Self::Link,
            TombstoneDeliverableRole::Requested => Self::Requested,
            TombstoneDeliverableRole::Supporting => Self::Supporting,
        }
    }
}

impl TryFrom<NewerFile> for NewerFileResponse {
    type Error = ApiProblem;

    fn try_from(newer: NewerFile) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .file_id(newer.file_id)
            .key(newer.key)
            .short_link(newer.short_link)
            .name(newer.name)
            .made_at(api_time(newer.made_at)?)
            .agent_id(newer.agent_id)
            .agent_name(newer.agent_name)
            .added_by(newer.added_by)
            .build())
    }
}

impl TryFrom<ResultDeliverableTombstone> for DeliverableTombstoneResponse {
    type Error = ApiProblem;

    fn try_from(tombstone: ResultDeliverableTombstone) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .key(tombstone.key)
            .short_link(tombstone.short_link)
            .tombstone(tombstone.tombstone)
            .tombstone_code(tombstone.tombstone_code)
            .tombstone_values(tombstone.tombstone_values)
            .name(tombstone.name)
            .role(tombstone.role)
            .newer(
                tombstone
                    .newer
                    .map(|newer| NewerFileResponse::try_from(*newer).map(Box::new))
                    .transpose()?,
            )
            .build())
    }
}

impl TryFrom<ResultDeliverable> for DeliverableResponse {
    type Error = ApiProblem;

    fn try_from(deliverable: ResultDeliverable) -> Result<Self, Self::Error> {
        match deliverable {
            ResultDeliverable::File(file) => Ok(Self::File(Box::new((*file).try_into()?))),
            ResultDeliverable::Tombstone(tombstone) => Ok(Self::Tombstone(tombstone.try_into()?)),
        }
    }
}

impl TryFrom<TaskResult> for TaskResultResponse {
    type Error = ApiProblem;

    fn try_from(result: TaskResult) -> Result<Self, Self::Error> {
        let deliverables = result
            .deliverables
            .into_iter()
            .map(DeliverableResponse::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        let decisions: Vec<DecisionResponse> =
            result.decisions.into_iter().map(Into::into).collect();
        let verified = result
            .verified
            .into_iter()
            .map(VerifiedItemResponse::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        let open: Vec<OpenNoteResponse> = result.open.into_iter().map(Into::into).collect();
        let empty_sections: Vec<ApiResultSection> =
            result.empty_sections.into_iter().map(Into::into).collect();
        Ok(Self::builder()
            .headline(result.headline)
            .deliverables(deliverables)
            .decisions(decisions)
            .verified(verified)
            .verified_count(result.verified_count)
            .open(open)
            .next(result.next)
            .confidence(result.confidence.map(Into::into))
            .empty_sections(empty_sections)
            .build())
    }
}

impl From<TaskFailure> for TaskFailureResponse {
    fn from(failure: TaskFailure) -> Self {
        Self::builder()
            .reason(failure.reason)
            .reason_code(failure.reason_code)
            .reason_values(failure.reason_values)
            .source(failure.source)
            .tried(failure.tried)
            .needs(failure.needs)
            .next(failure.next)
            .build()
    }
}

impl From<TaskCancellation> for TaskCancelReasonResponse {
    fn from(cancel: TaskCancellation) -> Self {
        Self::builder()
            .code(cancel.code)
            .words(cancel.words)
            .of(cancel.of.map(Into::into))
            .build()
    }
}

impl TryFrom<TaskResultRequest> for TaskResultInput {
    type Error = ApiProblem;

    fn try_from(request: TaskResultRequest) -> Result<Self, Self::Error> {
        let draft = TaskResultDraft::builder()
            .headline(request.headline)
            .decisions(
                request
                    .decisions
                    .unwrap_or_default()
                    .into_iter()
                    .map(Into::into)
                    .collect::<Vec<DecisionInput>>(),
            )
            .verified(
                request
                    .verified
                    .unwrap_or_default()
                    .into_iter()
                    .map(Into::into)
                    .collect::<Vec<VerifiedItemInput>>(),
            )
            .open(
                request
                    .open
                    .unwrap_or_default()
                    .into_iter()
                    .map(OpenNoteInput::try_from)
                    .collect::<Result<Vec<OpenNoteInput>, ApiProblem>>()?,
            )
            .next(request.next)
            .confidence(request.confidence.map(Into::into))
            .build();
        Self::try_new(draft).map_err(ApiProblem::from)
    }
}

impl TryFrom<ChangeTaskRequest> for TaskChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeTaskRequest) -> Result<Self, Self::Error> {
        let title = parse_optional_title(request.title)?;
        let result = request.result.map(TaskResultInput::try_from).transpose()?;
        let goal = request.goal.map(TaskGoalChange::from);
        let changes = Self::builder()
            .title(title)
            .state(None::<TaskState>)
            .result(result)
            .goal(goal)
            .build();
        changes.validate()?;
        Ok(changes)
    }
}

impl TryFrom<FinishTaskRequest> for TaskFinishInput {
    type Error = ApiProblem;

    fn try_from(request: FinishTaskRequest) -> Result<Self, Self::Error> {
        match request.state.as_str() {
            "done" => parse_done_input(request),
            "failed" => parse_failure_input(request),
            _ => Err(ApiProblem::invalid(
                "state",
                "invalid",
                message!(messages, "web-api-validation-failed-finish-state-choice"),
            )),
        }
    }
}

impl<'de> Deserialize<'de> for CancelReasonInput {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(CancelReasonVisitor)
    }
}

impl<S: Send + Sync> FromRequestParts<S> for ListTasksQuery {
    type Rejection = ApiProblem;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, ApiProblem> {
        let ApiQuery(values) =
            ApiQuery::<Vec<(String, String)>>::from_request_parts(parts, state).await?;
        if values.iter().any(|(key, _)| key == "own_open") {
            return Err(ApiProblem::invalid(
                "own_open",
                "invalid",
                message!(messages, "web-api-validation-failed-task-own-renamed"),
            ));
        }
        let ApiQuery(query) = ApiQuery::<Self>::from_request_parts(parts, state).await?;
        Ok(query)
    }
}

fn parse_list_filters(
    query: ListTasksQuery,
) -> Result<(TaskFilters, Option<String>, bool), ApiProblem> {
    let state = query
        .state
        .as_deref()
        .map(TaskState::try_from)
        .transpose()?;
    let keyword = query
        .keyword
        .map(TaskKeyword::try_from)
        .transpose()
        .map_err(|error| text_problem("keyword", error))?;
    let filters = TaskFilters::builder()
        .person(query.person)
        .agent(query.agent)
        .goal(query.goal)
        .state(state)
        .own(query.own)
        .claimable(query.claimable)
        .keyword(keyword)
        .build();
    filters.validate()?;
    Ok((filters, query.group, query.without_prompt))
}

impl TryFrom<ListTasksQuery> for TaskGroupQuery {
    type Error = ApiProblem;

    fn try_from(query: ListTasksQuery) -> Result<Self, Self::Error> {
        let (filters, raw_group, without_prompt) = parse_list_filters(query)?;
        let group = raw_group.as_deref().map(TaskGroup::try_from).transpose()?;
        Ok(Self {
            filters,
            group,
            without_prompt,
        })
    }
}

impl TryFrom<ListTasksQuery> for WebTaskGroupQuery {
    type Error = ApiProblem;

    fn try_from(query: ListTasksQuery) -> Result<Self, Self::Error> {
        let (filters, raw_group, without_prompt) = parse_list_filters(query)?;
        let group = raw_group
            .as_deref()
            .map(WebTaskGroup::try_from)
            .transpose()?;
        Ok(Self {
            filters,
            group,
            without_prompt,
        })
    }
}

impl ReadTaskQuery {
    fn included(&self) -> TaskIncludeRequest {
        match (self.include_outline, self.include_results) {
            (true, true) => TaskIncludeRequest::Both,
            (false, false) => TaskIncludeRequest::None,
            (true, false) => TaskIncludeRequest::Outline,
            (false, true) => TaskIncludeRequest::Results,
        }
    }

    fn include(
        &self,
        caller: &Caller,
        page: &PageQuery,
    ) -> Result<Option<TaskInclude>, ApiProblem> {
        match self.included() {
            TaskIncludeRequest::Both => Err(ApiProblem::invalid(
                "include_results",
                "invalid",
                message!(messages, "web-api-validation-failed-task-include-both"),
            )),
            TaskIncludeRequest::Outline => Ok(Some(TaskInclude::Outline(page_options(page)))),
            TaskIncludeRequest::Results => Ok(Some(TaskInclude::Results(page_options(page)))),
            TaskIncludeRequest::None if page.cursor().is_some() => Err(ApiProblem::invalid(
                "cursor",
                "invalid",
                if caller.is_agent() {
                    message!(messages, "web-api-validation-failed-task-cursor-agent")
                } else {
                    message!(messages, "web-api-validation-failed-task-cursor-person")
                },
            )),
            TaskIncludeRequest::None => Ok(None),
        }
    }
}

impl TryFrom<CreatedTask> for CreatedTaskResponse {
    type Error = ApiProblem;
    fn try_from(task: CreatedTask) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .claim(task.claim.map(TryInto::try_into).transpose()?)
            .outcome(WriteOutcome::Done)
            .parent(task.parent.map(Into::into))
            .goal(task.goal.map(Into::into))
            .key(task.key)
            .task_id(task.task_id)
            .short_link(task.short_link)
            .title(task.task_title)
            .removed(task.removed)
            .goals_to_file_under(Vec::new())
            .more_goals(false)
            .build())
    }
}

impl TryFrom<TaskSummary> for TaskSummaryResponse {
    type Error = ApiProblem;

    fn try_from(task: TaskSummary) -> Result<Self, Self::Error> {
        let (agent_vendor, agent_sponsor) = mark_fields(task.agent_mark);
        let (planner_agent_vendor, planner_agent_sponsor) = mark_fields(task.planner_agent_mark);
        Ok(Self::builder()
            .claim(task.claim.map(TryInto::try_into).transpose()?)
            .flags(task.flags)
            .parent(task.parent.map(Into::into))
            .goal(task.goal.map(Into::into))
            .key(task.key)
            .task_id(task.task_id)
            .short_link(task.short_link)
            .title(task.title)
            .state(task.state)
            .attempt(task.attempt)
            .review(task.review.map(Into::into))
            .review_words(task.review_words)
            .review_reason(task.review_reason)
            .review_revision(task.review_revision)
            .review_request(task.review_request.map(|request| request.map(Into::into)))
            .waiting_request(task.waiting_request.map(|request| request.map(Into::into)))
            .person(task.person)
            .person_id(task.person_id)
            .person_former(task.person_former)
            .agent_id(task.agent_id)
            .agent_name(task.agent_name)
            .agent_vendor(agent_vendor)
            .agent_sponsor(agent_sponsor)
            .holder_id(task.holder_id)
            .holder(task.holder)
            .state_reason(task.state_reason)
            .state_reason_code(task.state_reason_code)
            .state_reason_values(task.state_reason_values)
            .planner(task.planner)
            .planner_agent_id(task.planner_agent_id)
            .planner_agent_name(task.planner_agent_name)
            .planner_agent_vendor(planner_agent_vendor)
            .planner_agent_sponsor(planner_agent_sponsor)
            .last_activity_at(api_time(task.last_activity_at)?)
            .latest_checkpoint(task.latest_checkpoint.map(TryInto::try_into).transpose()?)
            .build())
    }
}

impl TryFrom<TaskSummary> for SpaceTaskSummaryResponse {
    type Error = ApiProblem;

    fn try_from(task: TaskSummary) -> Result<Self, Self::Error> {
        Ok(Self {
            group: task.group.map(TaskGroup::as_str),
            state_changed_at: api_time(task.state_changed_at)?,
            summary: task.try_into()?,
        })
    }
}

impl TryFrom<NamespaceTaskSummary> for NamespaceTaskSummaryResponse {
    type Error = ApiProblem;

    fn try_from(task: NamespaceTaskSummary) -> Result<Self, Self::Error> {
        Ok(Self {
            space: task.space.into(),
            summary: task.summary.try_into()?,
        })
    }
}

impl From<TaskListPromptAgent> for TaskListPromptAgentResponse {
    fn from(agent: TaskListPromptAgent) -> Self {
        Self {
            id: agent.id,
            name: agent.name,
        }
    }
}

impl From<TaskListPrompt> for TaskListPromptResponse {
    fn from(prompt: TaskListPrompt) -> Self {
        match prompt {
            TaskListPrompt::Connect {
                connect_message,
                connect_step,
                connected_tool,
                join_prompt,
                label,
            } => Self::Connect {
                connect_message,
                connect_step,
                connected_tool,
                join_prompt,
                label,
            },
            TaskListPrompt::Copy { agent, label, text } => Self::Copy {
                agent: agent.map(Into::into),
                label,
                text,
            },
        }
    }
}

impl TryFrom<TaskGroups> for TaskGroupsResponse {
    type Error = ApiProblem;

    fn try_from(page: TaskGroups) -> Result<Self, Self::Error> {
        let groups = page
            .groups
            .map(|gs| gs.into_iter().map(TaskGroupResponse::from).collect());
        let items = page
            .items
            .into_iter()
            .map(SpaceTaskSummaryResponse::try_from)
            .collect::<Result<Vec<_>, _>>()?;
        build_groups_response(page.space, items, groups, page.next_cursor, page.prompt)
    }
}

impl From<TaskGroupPage> for TaskGroupResponse {
    fn from(page: TaskGroupPage) -> Self {
        Self::builder()
            .group(page.group.as_str())
            .count(page.count)
            .next_cursor(page.next_cursor)
            .build()
    }
}

impl TryFrom<WebTaskGroups> for TaskGroupsResponse {
    type Error = ApiProblem;

    fn try_from(page: WebTaskGroups) -> Result<Self, Self::Error> {
        let groups = page.groups.map(|gs| {
            gs.into_iter()
                .map(|g| {
                    TaskGroupResponse::builder()
                        .group(g.group.as_str())
                        .count(g.count)
                        .next_cursor(g.next_cursor)
                        .has_failed(g.has_failed)
                        .build()
                })
                .collect()
        });
        let items = page
            .items
            .into_iter()
            .map(|item| {
                Ok::<_, ApiProblem>(SpaceTaskSummaryResponse {
                    group: Some(item.group.as_str()),
                    state_changed_at: api_time(item.summary.state_changed_at)?,
                    summary: item.summary.try_into()?,
                })
            })
            .collect::<Result<Vec<_>, _>>()?;
        build_groups_response(page.space, items, groups, page.next_cursor, page.prompt)
    }
}

fn build_groups_response(
    space: Option<SpaceIdentity>,
    items: Vec<SpaceTaskSummaryResponse>,
    groups: Option<Vec<TaskGroupResponse>>,
    next_cursor: Option<String>,
    prompt: Option<TaskListPrompt>,
) -> Result<TaskGroupsResponse, ApiProblem> {
    Ok(TaskGroupsResponse::builder()
        .space(space.map(Into::into))
        .items(items)
        .next_cursor(next_cursor)
        .groups(groups)
        .prompt(prompt.map(TaskListPromptResponse::from))
        .build())
}

impl From<SpaceIdentity> for TaskSpaceResponse {
    fn from(space: SpaceIdentity) -> Self {
        Self {
            id: space.id,
            slug: space.slug,
            name: space.name,
            state: space.state,
            archived_by: space.archived_by,
            archived_at: space.archived_at,
            hold: space.hold,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskWaitingPersonResponse {
    id: String,
    name: String,
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    former: bool,
}

impl From<TaskWaitingPerson> for TaskWaitingPersonResponse {
    fn from(person: TaskWaitingPerson) -> Self {
        Self {
            id: person.id,
            name: person.name,
            former: person.former,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskWaitingRequestResponse {
    id: String,
    key: String,
    kind: String,
    blocking: bool,
    #[schema(required = true)]
    waits_on: Option<TaskWaitingPersonResponse>,
    asked_at: ApiTime,
    #[schema(required = true)]
    short_link: Option<String>,
}

impl From<lorebay_core::TaskWaitingRequest> for TaskWaitingRequestResponse {
    fn from(request: lorebay_core::TaskWaitingRequest) -> Self {
        Self {
            id: request.id,
            key: request.key,
            kind: request.kind,
            blocking: request.blocking,
            asked_at: request.asked_at,
            short_link: request.short_link,
            waits_on: request.waits_on.map(Into::into),
        }
    }
}

fn waiting_responses(
    requests: Vec<RequestRead<lorebay_core::TaskWaitingRequest>>,
) -> Vec<RequestRead<TaskWaitingRequestResponse>> {
    requests
        .into_iter()
        .map(|request| request.map(Into::into))
        .collect()
}

fn link_response(link: TaskLink) -> TaskLinkResponse {
    let (agent_vendor, agent_sponsor) = mark_fields(link.agent_mark);
    TaskLinkResponse {
        task_id: link.task_id,
        key: link.key,
        short_link: link.short_link,
        title: link.title,
        state: link.state.into(),
        quiet: link.quiet.then_some(true),
        agent_name: link.agent_name,
        agent_vendor,
        agent_sponsor,
    }
}

fn link_responses(links: Vec<TaskLink>) -> Vec<TaskLinkResponse> {
    links.into_iter().map(link_response).collect()
}

fn removed_blocker_responses(
    removed: Vec<RemovedBlocker>,
) -> Result<Vec<RemovedBlockerResponse>, ApiProblem> {
    removed
        .into_iter()
        .map(|item| {
            Ok(RemovedBlockerResponse {
                task: link_response(item.task),
                by: item.by.into(),
                at: api_time(item.at)?,
            })
        })
        .collect()
}

fn knowledge_responses(links: Vec<TaskKnowledgeLink>) -> Vec<TaskKnowledgeResponse> {
    links
        .into_iter()
        .map(|link| TaskKnowledgeResponse {
            id: link.id,
            path: link.path,
            short_link: link.short_link,
            removed: link.removed,
        })
        .collect()
}

#[derive(Clone, Debug, Serialize, ToSchema)]
struct TaskConsumerResponse {
    id: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    sponsor: Option<PersonRef>,
}

impl TaskConsumerResponse {
    fn new(agent: AgentIdentity, mark: Option<Box<AgentMark>>) -> Self {
        Self {
            id: agent.id,
            name: agent.name,
            sponsor: mark.map(|mark| mark.sponsor),
        }
    }
}

impl TryFrom<TaskRead> for TaskResponse {
    type Error = ApiProblem;

    fn try_from(read: TaskRead) -> Result<Self, Self::Error> {
        let task = read.task;
        let mut summary = TaskSummary::from(task.clone());
        summary.flags.clone_from(&task.flags);
        let page = read.outline.map(api_page).transpose()?;
        let preview = read.preview.map(TryInto::try_into).transpose()?;
        let (state_changed_agent_vendor, state_changed_agent_sponsor) =
            mark_fields(task.state_changed_agent_mark.clone());
        Ok(Self::builder()
            .suggestions(read.suggestions)
            .checkpoint_count(task.checkpoint_count)
            .waiting_requests(waiting_responses(read.waiting_requests))
            .offer(read.offer.map(|offer| offer.map(TaskOfferResponse::from)))
            .offering(read.offering.map(Into::into))
            .space(TaskSpaceResponse::from(read.space))
            .state_changed_by(task.state_changed_by.clone())
            .state_changed_agent_id(task.state_changed_agent_id.clone())
            .state_changed_agent_name(task.state_changed_agent_name.clone())
            .state_changed_agent_vendor(state_changed_agent_vendor)
            .state_changed_agent_sponsor(state_changed_agent_sponsor)
            .result(
                task.result
                    .clone()
                    .map(TaskResultResponse::try_from)
                    .transpose()?,
            )
            .stepped_in(task.stepped_in.map(Into::into))
            .result_version(task.result_version)
            .verdicts(api_items(task.verdicts)?)
            .used_by(
                task.used_by
                    .map(|agent| TaskConsumerResponse::new(agent, task.used_by_mark)),
            )
            .return_reason(task.return_reason)
            .return_tag(task.return_tag.map(Into::into))
            .failure(task.failure.clone().map(TaskFailureResponse::from))
            .cancel_reason(
                task.cancel_reason
                    .clone()
                    .map(TaskCancelReasonResponse::from),
            )
            .side_effects(task.side_effects.clone())
            .created_at(api_time(task.created_at)?)
            .started_at(optional_time(task.started_at)?)
            .ended_at(optional_time(task.ended_at)?)
            .brief(task.brief.clone())
            .blocked_by(link_responses(task.blocked_by))
            .blocks(link_responses(task.blocks))
            .blockers_removed(removed_blocker_responses(task.blockers_removed)?)
            .subtasks(link_responses(task.subtasks))
            .more_subtasks(task.more_subtasks)
            .knowledge(knowledge_responses(task.knowledge))
            .summary(SpaceTaskSummaryResponse::try_from(summary)?)
            .files(api_items(read.files)?)
            .outline(
                page.map(TaskOutlineIncludeResponse::Page)
                    .or(preview.map(TaskOutlineIncludeResponse::Preview)),
            )
            .results(read.results.map(api_page).transpose()?)
            .build())
    }
}

impl TryFrom<AgentCheckpointPreview> for AgentCheckpointPreviewResponse {
    type Error = ApiProblem;

    fn try_from(preview: AgentCheckpointPreview) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .items(api_items(preview.items)?)
            .omitted(preview.omitted)
            .body_cut(preview.body_cut)
            .build())
    }
}

impl TryFrom<TaskHistory> for TaskHistoryResponse {
    type Error = ApiProblem;

    fn try_from(history: TaskHistory) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .items(api_items(history.items)?)
            .count(history.count)
            .next_cursor(history.next_cursor)
            .build())
    }
}

impl From<CheckpointResultAdded> for CheckpointResultAddedResponse {
    fn from(added: CheckpointResultAdded) -> Self {
        Self::builder()
            .decisions(added.decisions)
            .verified(added.verified)
            .open(added.open)
            .build()
    }
}

impl TryFrom<CheckpointResult> for CheckpointResultResponse {
    type Error = ApiProblem;

    fn try_from(snapshot: CheckpointResult) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .result(TaskResultResponse::try_from(snapshot.result)?)
            .added(snapshot.added)
            .notes_since(snapshot.notes_since)
            .build())
    }
}

impl From<CheckpointLack> for CheckpointLackResponse {
    fn from(lack: CheckpointLack) -> Self {
        Self::builder()
            .section(lack.section)
            .name(lack.name)
            .build()
    }
}

impl TryFrom<Checkpoint> for CheckpointResponse {
    type Error = ApiProblem;

    fn try_from(checkpoint: Checkpoint) -> Result<Self, Self::Error> {
        let (agent_vendor, agent_sponsor) = mark_fields(checkpoint.agent_mark);
        Ok(Self::builder()
            .id(checkpoint.id)
            .at(api_time(checkpoint.at)?)
            .agent(
                AgentIdentityResponse::builder()
                    .id(checkpoint.agent.id)
                    .name(checkpoint.agent.name)
                    .build(),
            )
            .agent_vendor(agent_vendor)
            .agent_sponsor(agent_sponsor)
            .headline(checkpoint.headline)
            .body(checkpoint.body)
            .steps(checkpoint.steps.map(Into::into))
            .chapter(checkpoint.chapter)
            .result(checkpoint.result.map(TryInto::try_into).transpose()?)
            .build())
    }
}

impl TryFrom<CheckpointAdded> for CheckpointAddedResponse {
    type Error = ApiProblem;

    fn try_from(checkpoint: CheckpointAdded) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .outcome(WriteOutcome::Done)
            .task_id(checkpoint.task_id)
            .key(checkpoint.key)
            .short_link(checkpoint.short_link)
            .title(checkpoint.title)
            .checkpoint(CheckpointResponse::try_from(checkpoint.checkpoint)?)
            .lacks(
                checkpoint
                    .lacks
                    .into_iter()
                    .map(Into::into)
                    .collect::<Vec<_>>(),
            )
            .next(checkpoint.next)
            .removed(checkpoint.removed)
            .used_task_ids(checkpoint.used_task_ids)
            .build())
    }
}

impl TryFrom<TaskResultVersion> for TaskResultVersionResponse {
    type Error = ApiProblem;

    fn try_from(version: TaskResultVersion) -> Result<Self, Self::Error> {
        let (agent_vendor, agent_sponsor) = mark_fields(version.agent_mark);
        Ok(Self::builder()
            .version(version.version)
            .result(TaskResultResponse::try_from(version.result)?)
            .person(version.person)
            .person_id(version.person_id)
            .agent_id(version.agent_id)
            .agent_name(version.agent_name)
            .agent_vendor(agent_vendor)
            .agent_sponsor(agent_sponsor)
            .created_at(api_time(version.created_at)?)
            .review(version.review)
            .review_words(version.review_words)
            .review_revision(version.review_revision)
            .used_by(version.used_by.map(agent_identity))
            .verdicts(api_items(version.verdicts)?)
            .build())
    }
}

/// The two fields an answer gives for an agent's mark.
pub(crate) fn mark_fields(
    mark: Option<Box<AgentMark>>,
) -> (Option<KnowledgeProposalVendor>, Option<PersonRef>) {
    mark.map(|mark| (mark.vendor, mark.sponsor)).unzip()
}

fn agent_identity(agent: AgentIdentity) -> AgentIdentityResponse {
    AgentIdentityResponse::builder()
        .id(agent.id)
        .name(agent.name)
        .build()
}

impl TryFrom<AgentFile> for AgentFileResponse {
    type Error = ApiProblem;

    fn try_from(file: AgentFile) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(file.id)
            .key(file.key)
            .short_link(file.short_link)
            .agent_id(file.agent_id)
            .agent_name(file.agent_name)
            .added_by(file.added_by)
            .file_name(file.file_name)
            .summary(file.summary)
            .role(file.role.map(Into::into))
            .text(file.text)
            .size(file.size)
            .scanned(file.scanned)
            .version(file.version)
            .version_id(file.version_id)
            .hash(file.hash)
            .state(file.state.map(Into::into))
            .link(file.link.map(TryInto::try_into).transpose()?)
            .created_at(api_time(file.created_at)?)
            .completed_at(api_time(file.completed_at)?)
            .build())
    }
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/tasks",
    operation_id = "list_namespace_tasks",
    description = "Lists the caller's party's working and waiting tasks by latest activity, omitting spaces refused by the caller policy before paging.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<NamespaceTaskSummaryResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "agent.no_space; agent.disconnected; agent.declined; agent.join_waiting; space.sponsor_removed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn list_namespace<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    page: PageQuery,
) -> Result<Json<Page<NamespaceTaskSummaryResponse>>, ApiProblem> {
    let page = list_namespace_tasks(state.library(), &caller, page_options(&page)).await?;
    Ok(Json(api_page(page)?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks",
    operation_id = "list_tasks",
    description = "Lists tasks in groups. The limit defaults to 20 per group, unless the server sets another.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        ListTasksQuery,
    ),
    responses(
        (status = 200, body = TaskGroupsResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed (claimable requires a write role); a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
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
    (NamespaceCaller(caller), language): (NamespaceCaller, Option<Extension<RequestLanguage>>),
    ApiPath(path): ApiPath<SpacePath>,
    query: ListTasksQuery,
    page: PageQuery,
) -> Result<(HeaderMap, Json<TaskGroupsResponse>), ApiProblem> {
    let tool = state.library().settings().core.pages.tool;
    let options = PageOptions::builder()
        .page_size(u64::from(page.limit_or(tool)))
        .cursor(page.cursor().map(str::to_owned))
        .build();
    let (mut response, page_space, mut prompt) =
        if !caller.is_agent() && caller.channel == Some(ActorChannel::Web) {
            let page = list_web_task_groups(
                state.library(),
                &caller,
                &path.space,
                options,
                query.try_into()?,
            )
            .await?;
            let (s, p) = (page.space.clone(), page.prompt.clone());
            (TaskGroupsResponse::try_from(page)?, s, p)
        } else {
            let page = list_task_groups(
                state.library(),
                &caller,
                &path.space,
                options,
                query.try_into()?,
            )
            .await?;
            let (s, p) = (page.space.clone(), page.prompt.clone());
            (TaskGroupsResponse::try_from(page)?, s, p)
        };
    let space = page_space
        .as_ref()
        .map_or(path.space.as_str(), |space| space.id.as_str());
    let language = join_prompt_language(language);
    let mut headers = HeaderMap::new();
    if fill_connect_prompt(&state, &caller, space, &mut prompt, language.locale()).await? {
        language.apply(&mut headers);
    }
    response.prompt = prompt.map(TaskListPromptResponse::from);
    Ok((headers, Json(response)))
}

async fn fill_connect_prompt<S: WebApiState>(
    state: &S,
    caller: &Caller,
    space: &str,
    prompt: &mut Option<TaskListPrompt>,
    locale: Locale,
) -> Result<bool, ApiProblem> {
    let Some(TaskListPrompt::Connect {
        connect_message,
        connect_step,
        connected_tool,
        join_prompt,
        ..
    }) = prompt
    else {
        return Ok(false);
    };
    let tools = state
        .live_agent_tools(&caller.tenant_id, caller.person_id())
        .await
        .map_err(|error| ApiProblem::internal(error.as_ref()))?;
    match get_space_join_prompt_for_tool(
        state.library(),
        caller,
        space,
        JoinPromptRequest::builder()
            .tool(None)
            .locale(locale)
            .connect_step(ConnectStep::UnlessLive)
            .naming(ToolNaming::Look)
            .build(),
        &tools,
    )
    .await
    {
        Ok(join) => {
            *connect_message = join.connect_message;
            *connect_step = join.connect_step;
            *connected_tool = join.connected_tool;
            *join_prompt = connected_tool.is_some().then_some(join.prompt);
            Ok(connect_step.is_some())
        }
        Err(
            error @ (AgentMembershipError::Database(_)
            | AgentMembershipError::Internal(_)
            | AgentMembershipError::Space(
                SpaceAccessError::Database(_)
                | SpaceAccessError::Internal(_)
                | SpaceAccessError::StalePlan
                | SpaceAccessError::Tenant(TenantError::Database(_) | TenantError::Internal(_)),
            )),
        ) => Err(error.into()),
        Err(_) => Ok(false),
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks",
    operation_id = "create_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = CreateTaskRequest,
    responses(
        (status = 201, body = CreatedTaskResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; task.other_sponsor; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.claim_lapsed; task.goal_not_in_force; task.not_holder; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<CreateTaskRequest>,
) -> Result<(StatusCode, Json<CreatedTaskResponse>), ApiProblem> {
    let (parent, goal, title): (Option<String>, Option<String>, TaskTitle) = (
        request.parent.clone(),
        request.goal.clone(),
        request.clone().try_into()?,
    );
    caller.agent()?;
    let operation = if parent.is_some() {
        WriteOperation::CreateTask
    } else {
        WriteOperation::StartTask
    };
    let space = if key.is_some() {
        resolve_write_space(state.library(), &caller, &path.space, operation).await?
    } else {
        path.space.clone()
    };
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks",
        if key.is_some() {
            vec![Uuid::parse_str(&space).map_err(anyhow::Error::from)?]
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
    let new_task = requested_task(&request, title, goal);
    let task = match write_once(state.library(), call, async |write| {
        let task = if let Some(parent) = parent.as_deref() {
            plan_task(write, &caller, &space, parent, new_task).await?
        } else {
            create_task(write, &caller, &space, new_task).await?
        };
        let outcome = RecordedOutcome {
            status: 201_u16,
            result_ids: vec![task_record(task.task_id.expose())?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?
    {
        Written::First(task) => task,
        Written::Repeated(outcome) => {
            repeat_created_task(state.library(), &caller, &outcome).await?
        }
    };
    let response = attach_start_goals(state.library(), &caller, parent.is_none(), task).await?;
    Ok((StatusCode::CREATED, Json(response)))
}

async fn attach_start_goals(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    started: bool,
    task: CreatedTask,
) -> Result<CreatedTaskResponse, ApiProblem> {
    let offer_space = (started && task.goal.is_none()).then(|| task.space_id.to_string());
    let mut response: CreatedTaskResponse = task.try_into()?;
    if let Some(space_id) = offer_space {
        let (goals, more) = goals_to_file_under(library, caller, &space_id).await;
        response.goals_to_file_under = goals.into_iter().map(Into::into).collect();
        response.more_goals = more;
    }
    Ok(response)
}

fn requested_task(request: &CreateTaskRequest, title: TaskTitle, goal: Option<String>) -> NewTask {
    NewTask::builder()
        .title(title)
        .goal(goal)
        .brief(request.brief.clone())
        .blocked_by(request.blocked_by.clone())
        .knowledge(request.knowledge.clone())
        .build()
}

async fn repeat_created_task(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    outcome: &RecordedOutcome,
) -> Result<CreatedTask, ApiProblem> {
    let id = encode_task_id(outcome.result_ids[0]);
    let read = read_task_by_id(library, caller, &id, None).await?;
    Ok(CreatedTask {
        claim: read.task.claim,
        parent: read.task.parent,
        goal: read.task.goal,
        space_id: Uuid::parse_str(&read.space.id).map_err(anyhow::Error::from)?,
        task_title: read.task.title,
        key: read.task.key,
        task_id: read.task.task_id,
        short_link: read.task.short_link,
        removed: Vec::new(),
    })
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    operation_id = "get_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        PageQuery,
        ReadTaskQuery,
    ),
    responses(
        (status = 200, body = TaskResponse),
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
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    page: Result<PageQuery, ProblemResponse>,
    query: Result<ApiQuery<ReadTaskQuery>, ProblemResponse>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let (include, opening) = read_arguments(&state, &caller, (page, query))?;
    let task = read_task(
        state.library(),
        &caller,
        &path.space,
        path.task.expose(),
        include,
    )
    .await?;
    read_response(&state, &caller, task, opening).await
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/tasks/{task}",
    operation_id = "get_namespace_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("task" = String, Path, description = "The task's ID"),
        PageQuery,
        ReadTaskQuery,
    ),
    responses(
        (status = 200, body = TaskResponse),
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
pub(crate) async fn read_by_id<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<NamespaceTaskPath>,
    page: Result<PageQuery, ProblemResponse>,
    query: Result<ApiQuery<ReadTaskQuery>, ProblemResponse>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let (include, opening) = read_arguments(&state, &caller, (page, query))?;
    let task = read_task_by_id(state.library(), &caller, path.task.expose(), include).await?;
    read_response(&state, &caller, task, opening).await
}

async fn read_response(
    state: &impl WebApiState,
    caller: &Caller,
    read: TaskRead,
    opening: Option<Uuid>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let mut hears_next_chat = None;
    if caller.person().is_ok()
        && caller.person_id() == read.task.person_id
        && read.rework.is_none_or(|facts| facts.agent_active)
        && let Some(agent_id) = read.task.agent_id.as_deref()
        && state.agent_hears_next_chat(caller, agent_id).await?
    {
        hears_next_chat = Some(true);
    }
    record_task_opening_if_needed(state.library(), caller, &read, opening).await?;
    let rework = read.rework;
    let mut response = TaskResponse::try_from(read)?;
    response.hears_next_chat = hears_next_chat;
    response.agent_active = rework.map(|facts| facts.agent_active);
    response.sponsor_can_rework = rework.map(|facts| facts.sponsor_can_rework);
    Ok(Json(response))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    operation_id = "change_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = ChangeTaskRequest,
    responses(
        (status = 200, body = TaskWriteResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.canceled; task.claim_lapsed; task.failed; task.goal_not_in_force; task.not_holder; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired; task.passage_not_deliverable; task.passage_not_text; task.passage_version_mismatch; task.passage_out_of_range; task.passage_quote_missing; task.passage_ambiguous", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ChangeTaskRequest>,
) -> Result<Json<TaskWriteResponse>, ApiProblem> {
    let mut changes: TaskChanges = request.clone().try_into()?;
    changes.validate()?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "PATCH",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ChangeTask,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    resolve_passages_if_fresh(&state, &call, target, changes.result.as_mut()).await?;
    let written = write_once(state.library(), call, async |write| {
        let task = change_task(write, &caller, target, changes).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![task_record(task.read.task.task_id.expose())?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => TaskWrite {
            reviewer_note: None,
            read: read_task_by_id(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                None,
            )
            .await?,
            removed: Vec::new(),
            say: None,
            address: None,
            review_request: None,
        },
    };
    Ok(Json(task.try_into()?))
}

async fn resolve_passages_if_fresh<S: WebApiState>(
    state: &S,
    call: &WriteCall<'_>,
    target: TaskTarget<'_>,
    result: Option<&mut TaskResultInput>,
) -> Result<(), ApiProblem> {
    if let Some(result) = result.filter(|result| result.needs_passage_lookup())
        && find_repeat::<ApiProblem>(state.library(), call)
            .await?
            .is_none()
    {
        let streams = state.file_streams();
        resolve_result_passages(
            (state.library(), streams),
            call.caller,
            call.operation,
            target,
            result,
        )
        .await?;
    }
    Ok(())
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
    operation_id = "claim_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body(content = Option<ClaimTaskRequest>, description = "Optional claim options; leave empty to claim without taking over."),
    responses(
        (status = 200, body = WriteResult<TaskResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; agent_sign_in.ended; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; agent.declined; agent.disconnected; agent.join_waiting; agent.no_space; space.sponsor_removed; task.agent_only; task.other_sponsor; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.canceled; task.claim_lapsed; task.failed; task.held; task.state_invalid; task.taken; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "agent.not_named; validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn claim<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    request: Request,
) -> Result<Json<WriteResult<TaskResponse>>, ApiProblem> {
    caller.agent()?;
    let take_over = optional_claim_body(request)
        .await?
        .is_some_and(|body| body.take_over);
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
        ids,
    );
    let holding_session = caller.holding_session();
    let keyed = if take_over {
        keyed_write(&caller, key, call, Some(&(holding_session, true)))?
    } else {
        keyed_write(&caller, key, call, Some(&holding_session))?
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ClaimTask,
        target: CallTarget::Object(lorebay_core::TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let written = write_once(state.library(), call, async |write| {
        let task = if take_over {
            take_over_task(write, &caller, target).await?
        } else {
            claim_task(write, &caller, target).await?
        };
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![
                decode_task_id(task.task.task_id.expose())
                    .ok_or_else(|| anyhow::anyhow!("Invalid task identity"))?,
            ],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => {
            read_task_by_id(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                None,
            )
            .await?
        }
    };
    Ok(Json(WriteResult::done(TaskResponse::try_from(task)?)))
}

async fn optional_claim_body(mut request: Request) -> Result<Option<ClaimTaskRequest>, ApiProblem> {
    let limit = HttpLimits::of(request.extensions()).body_limit;
    let content_type = request
        .headers()
        .get(CONTENT_TYPE)
        .map(|value| {
            String::from_utf8_lossy(value.as_bytes())
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
        })
        .filter(|value| !value.is_empty());
    // Read bounded bytes first so an empty body succeeds regardless of Content-Type.
    DefaultBodyLimit::max(limit).apply(&mut request);
    let bytes = Bytes::from_request(request, &())
        .await
        .map_err(|rejection| {
            if rejection.status() == StatusCode::PAYLOAD_TOO_LARGE {
                ApiProblem::from(ProblemResponse::from(payload_too_large(limit)))
            } else {
                ApiProblem::from(ProblemResponse::from(malformed()))
            }
        })?;
    if bytes.is_empty() {
        return Ok(None);
    }
    let is_json = content_type
        .as_deref()
        .is_some_and(|ct| ct == "application/json" || ct.ends_with("+json"));
    if !is_json {
        return Err(ProblemResponse::from(
            content_type
                .as_deref()
                .map_or_else(missing_content_type, unsupported_media_type),
        )
        .into());
    }
    // Accept explicit JSON `null` as no options, matching Optional request bodies.
    serde_json::from_slice::<Option<ClaimTaskRequest>>(&bytes)
        .map_err(|_| ProblemResponse::from(malformed()).into())
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints",
    operation_id = "add_checkpoint",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = AddCheckpointRequest,
    responses(
        (status = 201, body = CheckpointAddedResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; task.other_sponsor; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.canceled; task.claim_lapsed; task.failed; task.not_holder; task.state_invalid; goal.not_joined; goal.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired; task.passage_not_deliverable; task.passage_not_text; task.passage_version_mismatch; task.passage_out_of_range; task.passage_quote_missing; task.passage_ambiguous", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn append_checkpoint<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<AddCheckpointRequest>,
) -> Result<(StatusCode, Json<CheckpointAddedResponse>), ApiProblem> {
    let mut changes: NewCheckpoint = request.clone().try_into()?;
    caller.agent()?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::AddCheckpoint,
        target: CallTarget::Object(lorebay_core::TargetKind::Task, &task_id),
    };
    resolve_passages_if_fresh(&state, &call, target, changes.result.as_mut()).await?;
    let written = write_once(state.library(), call, async |write| {
        let checkpoint = add_checkpoint(write, &caller, target, changes).await?;
        let outcome = checkpoint_receipt(&checkpoint)?;
        Ok::<_, ApiProblem>((checkpoint, outcome))
    })
    .await?;
    let checkpoint = match written {
        Written::First(checkpoint) => checkpoint,
        Written::Repeated(outcome) => {
            let mut checkpoint = read_checkpoint(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                &outcome.result_ids[1].to_string(),
            )
            .await?;
            checkpoint.used_task_ids = outcome
                .result_ids
                .into_iter()
                .skip(2)
                .map(encode_task_id)
                .collect();
            checkpoint
        }
    };
    Ok((StatusCode::CREATED, Json(checkpoint.try_into()?)))
}

fn checkpoint_receipt(checkpoint: &CheckpointAdded) -> Result<RecordedOutcome, ApiProblem> {
    let mut result_ids = vec![
        task_record(checkpoint.task_id.expose())?,
        Uuid::parse_str(&checkpoint.checkpoint.id).map_err(anyhow::Error::from)?,
    ];
    for source in &checkpoint.used_task_ids {
        result_ids.push(task_record(source)?);
    }
    Ok(RecordedOutcome {
        status: 201,
        result_ids,
        erasure_entry_id: None,
    })
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/history",
    operation_id = "get_task_history",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = TaskHistoryResponse),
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
pub(crate) async fn history<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    ApiQuery(query): ApiQuery<Vec<(String, String)>>,
) -> Result<Json<TaskHistoryResponse>, ApiProblem> {
    let target = TaskTarget {
        path_space: Some(&path.space),
        task_id: path.task.expose(),
    };
    let page = HistoryPageInput::builder()
        .limit(page_argument(&query, "limit"))
        .cursor(page_argument(&query, "cursor"))
        .build();
    let history = read_task_history(state.library(), &caller, target, page).await?;
    Ok(Json(history.try_into()?))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
    operation_id = "get_task_outline",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("chapter" = Option<i64>, Query, minimum = 1, description = "One chapter number, including its body and records"),
        ("since" = Option<String>, Query, description = "A saved outline revision, without text=true. An unusable revision requires a fresh outline. Changes without an event, such as a renewed claim, held pick, passed deadline, or Host rule change, appear on a read without since."),
        ("order" = inline(Option<OutlineOrderParam>), Query, description = "oldest (default) or newest"),
        PageQuery,
        ("text" = Option<bool>, Query, description = "true gives the outline as text of at most 8,000 characters, without since, limit or cursor"),
        ("part" = Option<i64>, Query, minimum = 1, description = "With text=true, one part of a text in parts; part 2 and later need revision"),
        ("revision" = Option<String>, Query, description = "With text=true, the revision a text answer gave, to read a part of it. It isn't a since value."),
    ),
    responses(
        (status = 200, description = "The typed outline, or with text=true its text", body = TaskOutlineAnswer),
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
pub(crate) async fn outline<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    ApiQuery(query): ApiQuery<Vec<(String, String)>>,
) -> Result<Json<TaskOutlineAnswer>, ApiProblem> {
    let library = state.library();
    let task = path.task.expose();
    let as_text = match outline_form(&query, &["part", "revision"]) {
        Ok(as_text) => as_text,
        Err(field) => {
            // Access comes before arguments, so a task out of reach stays not found.
            let input = TaskOutlineInput::builder().build();
            read_task_outline(library, &caller, &path.space, task, input).await?;
            let detail = message!(
                messages,
                "web-api-validation-failed-outline-argument",
                field = lorebay_messages::Value::Text(field.to_owned())
            );
            return Err(ApiProblem::invalid(field, "invalid", detail));
        }
    };
    if as_text {
        let target = TaskTarget {
            path_space: Some(&path.space),
            task_id: task,
        };
        let input = TaskOutlineTextInput::builder()
            .chapter(page_argument(&query, "chapter"))
            .part(page_argument(&query, "part"))
            .revision(page_argument(&query, "revision"))
            .order(page_argument(&query, "order"))
            .build();
        let text = read_task_outline_text(library, &caller, target, input).await?;
        return Ok(Json(TaskOutlineAnswer::Text(text.into())));
    }
    let input = TaskOutlineInput::builder()
        .since(page_argument(&query, "since"))
        .chapter(page_argument(&query, "chapter"))
        .order(page_argument(&query, "order"))
        .limit(page_argument(&query, "limit"))
        .cursor(page_argument(&query, "cursor"))
        .build();
    let outline = read_task_outline(library, &caller, &path.space, task, input).await?;
    Ok(Json(TaskOutlineAnswer::Records(Box::new(
        outline.try_into()?,
    ))))
}

/// Whether the query asks for the text, or the argument that the asked form doesn't take.
pub(crate) fn outline_form(
    query: &[(String, String)],
    text_only: &[&'static str],
) -> Result<bool, &'static str> {
    let sent = |name: &str| query.iter().any(|(key, _)| key == name);
    let as_text = match page_argument(query, "text") {
        None => false,
        Some(PageArgument::Text(value)) if value == "false" => false,
        Some(PageArgument::Text(value)) if value == "true" => true,
        Some(_) => return Err("text"),
    };
    let others = if as_text {
        &["since", "limit", "cursor"]
    } else {
        text_only
    };
    match others.iter().find(|name| sent(name)) {
        Some(name) => Err(name),
        None => Ok(as_text),
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish",
    operation_id = "finish_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = FinishTaskRequest,
    responses(
        (status = 200, body = TaskWriteResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.canceled; task.claim_lapsed; task.failed; task.not_holder; task.state_invalid; goal.not_joined; goal.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired; task.passage_not_deliverable; task.passage_not_text; task.passage_version_mismatch; task.passage_out_of_range; task.passage_quote_missing; task.passage_ambiguous", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn finish<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<FinishTaskRequest>,
) -> Result<Json<TaskWriteResponse>, ApiProblem> {
    let mut changes: TaskFinishInput = request.clone().try_into()?;
    changes.validate()?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::FinishTask,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    resolve_passages_if_fresh(&state, &call, target, changes.result.as_mut()).await?;
    let written = write_once(state.library(), call, async |write| {
        let task = finish_task(write, &caller, target, changes).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![task_record(task.read.task.task_id.expose())?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => TaskWrite {
            reviewer_note: None,
            read: read_task_by_id(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                None,
            )
            .await?,
            removed: Vec::new(),
            say: None,
            address: None,
            review_request: None,
        },
    };
    Ok(Json(task.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
    operation_id = "cancel_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = CancelTaskRequest,
    responses(
        (status = 200, body = TaskWriteResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.claim_lapsed; task.not_abandoned; task.not_holder; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn cancel<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<CancelTaskRequest>,
) -> Result<Json<TaskWriteResponse>, ApiProblem> {
    let changes = parse_cancel_input(&caller, &request)?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::CancelTask,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let written = write_once(state.library(), call, async |write| {
        let task = cancel_task(write, &caller, target, changes).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![task_record(task.read.task.task_id.expose())?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => TaskWrite {
            reviewer_note: None,
            read: read_task_by_id(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                None,
            )
            .await?,
            removed: Vec::new(),
            say: None,
            address: None,
            review_request: None,
        },
    };
    Ok(Json(task.try_into()?))
}

async fn resolve_pinned_blocker<S: WebApiState>(
    state: &S,
    caller: &Caller,
    space: &str,
    blocker: &str,
    ids: &mut Vec<Uuid>,
) -> Result<Option<String>, ApiProblem> {
    match read_task(state.library(), caller, space, blocker, None).await {
        Ok(read) => {
            let id = read.task.task_id.expose().to_owned();
            ids.push(task_record(&id)?);
            Ok(Some(id))
        }
        Err(TaskError::Access(TaskAccessError::NotFound) | TaskError::NotFound) => {
            // Deleted blockers keep the same idempotency digest when addressed by canonical ID.
            if let Some(uuid) = decode_task_id(blocker) {
                ids.push(uuid);
                Ok(Some(encode_task_id(uuid)))
            } else {
                Ok(None)
            }
        }
        Err(error) => Err(error.into()),
    }
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/blockers/{blocker}",
    operation_id = "remove_task_blocker",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("blocker" = String, Path, description = "The canceled blocker task's key or ID"),
    ),
    responses(
        (status = 200, body = TaskWriteResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.state_invalid; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn remove_blocker<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<RemoveTaskBlockerPath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<TaskWriteResponse>, ApiProblem> {
    let task_path = TaskPath {
        space: path.space,
        task: path.task,
    };
    let (space, task_id, mut ids) = resolve_task_write(&state, &caller, &task_path, key).await?;
    let pinned_blocker = if key.is_some() {
        resolve_pinned_blocker(&state, &caller, &space, &path.blocker, &mut ids).await?
    } else {
        None
    };
    let call = (
        "DELETE",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/blockers/{blocker}",
        ids,
    );
    let fingerprint = pinned_blocker.as_deref().unwrap_or(&path.blocker);
    let keyed = keyed_write(&caller, key, call, Some(&fingerprint))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RemoveTaskBlocker,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let input = RemoveTaskBlockerInput::builder()
        .blocker(pinned_blocker.unwrap_or(path.blocker))
        .build();
    let written = write_once(state.library(), call, async |write| {
        let task = remove_task_blocker(write, &caller, target, input).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![task_record(task.read.task.task_id.expose())?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => {
            repeated_task_write(state.library(), &caller, &outcome).await?
        }
    };
    Ok(Json(task.try_into()?))
}

async fn repeated_task_write(
    library: &lorebay_core::LibraryState,
    caller: &Caller,
    outcome: &RecordedOutcome,
) -> Result<TaskWrite, ApiProblem> {
    Ok(TaskWrite {
        reviewer_note: None,
        read: read_task_by_id(
            library,
            caller,
            &encode_task_id(outcome.result_ids[0]),
            None,
        )
        .await?,
        removed: Vec::new(),
        say: None,
        address: None,
        review_request: None,
    })
}

// The include and the opening a task read asks for.
fn read_arguments<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (page, query): (
        Result<PageQuery, ProblemResponse>,
        Result<ApiQuery<ReadTaskQuery>, ProblemResponse>,
    ),
) -> Result<(Option<TaskInclude>, Option<Uuid>), ApiProblem> {
    let opening = match &query {
        Ok(ApiQuery(query)) => opening_id(state, query.opening.as_deref())?,
        Err(_) => None,
    };
    let include = match query {
        Ok(ApiQuery(query)) if TaskInclude::previews(caller, query.included()) => {
            Some(TaskInclude::Preview(checkpoint_size))
        }
        query => {
            let page = page?;
            query?.0.include(caller, &page)?
        }
    };
    Ok((include, opening))
}

pub(crate) fn routes<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    let task = apply_body_limit(
        Router::new()
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks",
                get(list::<S>).post(create::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}",
                get(read::<S>).patch(change::<S>),
            ),
        sizes.task,
    );
    let checkpoint = apply_body_limit(
        Router::new().route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints",
            post(append_checkpoint::<S>),
        ),
        sizes.checkpoint,
    );
    let finish = apply_body_limit(
        Router::new().route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish",
            post(finish::<S>),
        ),
        sizes.finish,
    );

    Router::new()
        .merge(task)
        .merge(checkpoint)
        .merge(finish)
        .merge(verdict_routes(sizes.verdict))
        .merge(suggestion_routes::<S>())
        .route("/namespaces/{namespace}/tasks", get(list_namespace::<S>))
        .route("/namespaces/{namespace}/tasks/{task}", get(read_by_id::<S>))
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
            post(claim::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/history",
            get(history::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
            get(outline::<S>),
        )
}

fn verdict_routes<S: WebApiState>(bytes: usize) -> Router<S> {
    apply_body_limit(
        Router::new()
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
                post(cancel::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/blockers/{blocker}",
                delete(remove_blocker::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/review",
                post(review::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept",
                post(accept::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/return",
                post(return_task::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/not-me",
                post(not_me_task::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline",
                post(decline::<S>),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify",
                post(verify::<S>),
            ),
        bytes,
    )
}

#[derive(Clone)]
enum VerdictCommand {
    Accept(AcceptTaskInput),
    Decline(DeclineTaskInput),
    Return(ReturnTaskInput),
}

impl VerdictCommand {
    const fn route_and_operation(&self) -> (&'static str, WriteOperation) {
        match self {
            Self::Accept(_) => (
                "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept",
                WriteOperation::AcceptTask,
            ),
            Self::Return(_) => (
                "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return",
                WriteOperation::ReturnTask,
            ),
            Self::Decline(_) => (
                "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline",
                WriteOperation::DeclineTask,
            ),
        }
    }
}

enum VerdictExit {
    Problem(ApiProblem),
    Waiting(StepUpWait),
}

impl From<TaskError> for VerdictExit {
    fn from(error: TaskError) -> Self {
        match error {
            TaskError::NeedsClick(wait) => Self::Waiting(*wait),
            other => Self::Problem(other.into()),
        }
    }
}

impl From<lorebay_http::IdempotencyError> for VerdictExit {
    fn from(error: lorebay_http::IdempotencyError) -> Self {
        Self::Problem(error.into())
    }
}

impl From<lorebay_core::SpaceError> for VerdictExit {
    fn from(error: lorebay_core::SpaceError) -> Self {
        Self::Problem(error.into())
    }
}

impl From<anyhow::Error> for VerdictExit {
    fn from(error: anyhow::Error) -> Self {
        Self::Problem(error.into())
    }
}

async fn run_task_verdict<S: WebApiState, R: Serialize>(
    (state, caller): (&S, &Caller),
    (path, key): (&TaskPath, Option<IdempotencyKey>),
    request: &R,
    command: VerdictCommand,
) -> Result<Response, ApiProblem> {
    let (route, operation) = command.route_and_operation();
    let (space, task_id, ids) = resolve_task_write(state, caller, path, key).await?;
    let keyed = keyed_write(caller, key, ("POST", route, ids), Some(request))?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let records_refusal = !caller.is_agent();
    let refusal = |exit: &VerdictExit| match exit {
        VerdictExit::Problem(problem) if records_refusal => recorded_refusal_status(problem),
        _ => None,
    };
    let written = write_once_or_refuse(state.library(), call, refusal, async |write| {
        let outcome = match command {
            VerdictCommand::Accept(input) => accept_task(write, caller, target, input).await?,
            VerdictCommand::Return(input) => core_return_task(write, caller, target, input).await?,
            VerdictCommand::Decline(input) => decline_task(write, caller, target, input).await?,
        };
        let verdict_id = Uuid::parse_str(&outcome.verdict.id)
            .map_err(|_| anyhow::anyhow!("Invalid verdict identity"))?;
        let recorded = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![verdict_id],
            erasure_entry_id: None,
        };
        Ok::<_, VerdictExit>((outcome, recorded))
    })
    .await;
    let outcome = match written {
        Ok(Written::First(outcome)) => outcome,
        Ok(Written::Repeated(recorded)) => {
            read_task_verdict(state.library(), caller, &task_id, recorded.result_ids[0]).await?
        }
        Err(VerdictExit::Waiting(wait)) => {
            return Ok((
                StatusCode::ACCEPTED,
                Json(WaitingApprovalResponse::from(wait)),
            )
                .into_response());
        }
        Err(VerdictExit::Problem(problem)) => {
            keep_refusal(state.library(), caller, keyed.as_ref(), &problem).await;
            return Err(problem);
        }
    };
    let say = lorebay_core::relay_copy_say(state.library(), caller, operation, &outcome.verdict.id)
        .await?;
    let mut response = VerdictTaskResponse::try_from(outcome)?;
    response.say = say;
    Ok(Json(response).into_response())
}

const NOT_ME_TASK_PATH: &str = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/not-me";

#[utoipa::path(
    post, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/not-me", operation_id = "not_me_task",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("task" = String, Path)),
    request_body = NotMeTaskInput,
    responses(
        (status = 200, body = TaskTakenBackResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; session.ended; cli_sign_in.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.preview_changed; space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json")
    )
)]
pub(crate) async fn not_me_task<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<NotMeTaskInput>,
) -> Result<Json<TaskTakenBackResponse>, ApiProblem> {
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key)
        .await
        .map_err(ApiProblem::hide_not_found)?;
    let keyed = keyed_write(&caller, key, ("POST", NOT_ME_TASK_PATH, ids), Some(&input))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::NotMeTask,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let records_refusal = !caller.is_agent();
    let refusal = |problem: &ApiProblem| {
        records_refusal
            .then(|| recorded_refusal_status(problem))
            .flatten()
    };
    let written = match write_once_or_refuse(state.library(), call, refusal, async |write| {
        let outcome = core_not_me_task(write, &caller, target, input).await?;
        let decision = Uuid::parse_str(&outcome.decision).map_err(anyhow::Error::from)?;
        let recorded = RecordedOutcome {
            status: 200,
            result_ids: vec![decision],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((outcome, recorded))
    })
    .await
    {
        Ok(written) => written,
        Err(problem) => {
            keep_refusal(state.library(), &caller, keyed.as_ref(), &problem).await;
            return Err(problem);
        }
    };
    let outcome = match written {
        Written::First(outcome) => outcome,
        Written::Repeated(recorded) => {
            let decision = recorded
                .result_ids
                .first()
                .copied()
                .ok_or_else(|| anyhow::anyhow!("Missing recorded verdict identity"))?;
            read_task_take_back(state.library(), &caller, &task_id, decision).await?
        }
    };
    Ok(Json(outcome.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/accept",
    operation_id = "accept_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = AcceptTaskRequest,
    responses(
        (status = 200, body = VerdictTaskResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.version_changed; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn accept<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<AcceptTaskRequest>,
) -> Result<Response, ApiProblem> {
    let input = AcceptTaskInput::try_from(request.clone())?;
    run_task_verdict(
        (&state, &caller),
        (&path, key),
        &request,
        VerdictCommand::Accept(input),
    )
    .await
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/return",
    operation_id = "return_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = ReturnTaskRequest,
    responses(
        (status = 200, body = VerdictTaskResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.version_changed; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(crate) async fn return_task<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ReturnTaskRequest>,
) -> Result<Response, ApiProblem> {
    let input = ReturnTaskInput::try_from(request.clone())?;
    run_task_verdict(
        (&state, &caller),
        (&path, key),
        &request,
        VerdictCommand::Return(input),
    )
    .await
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/decline",
    operation_id = "decline_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = DeclineTaskRequest,
    responses(
        (status = 200, body = VerdictTaskResponse),
        (status = 202, body = WaitingApprovalResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; request.relay_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "idempotency.not_recorded; request.already_decided; request.version_changed; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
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
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<DeclineTaskRequest>,
) -> Result<Response, ApiProblem> {
    let input = DeclineTaskInput::try_from(request.clone())?;
    run_task_verdict(
        (&state, &caller),
        (&path, key),
        &request,
        VerdictCommand::Decline(input),
    )
    .await
}

fn parse_verdict_version(version: Option<i64>) -> Result<i64, ApiProblem> {
    match version {
        None => Err(ApiProblem::invalid(
            "version",
            "required",
            message!(messages, "web-api-validation-failed-task-verdict-version"),
        )),
        Some(version) if version < 1 => Err(ApiProblem::invalid(
            "version",
            "invalid",
            message!(lorebay_core, "core-validation-failed-positive-version"),
        )),
        Some(version) => Ok(version),
    }
}

fn parse_review_revision(revision: Option<i64>) -> Result<i64, ApiProblem> {
    match revision {
        None => Ok(0),
        Some(revision) if revision < 0 => Err(ApiProblem::invalid(
            "review_revision",
            "invalid",
            message!(lorebay_core, "core-validation-failed-non-negative-revision"),
        )),
        Some(revision) => Ok(revision),
    }
}

impl TryFrom<AcceptTaskRequest> for AcceptTaskInput {
    type Error = ApiProblem;

    fn try_from(request: AcceptTaskRequest) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .version(parse_verdict_version(request.version)?)
            .review_revision(parse_review_revision(request.review_revision)?)
            .quote(request.quote)
            .build())
    }
}

impl TryFrom<ReturnTaskRequest> for ReturnTaskInput {
    type Error = ApiProblem;

    fn try_from(request: ReturnTaskRequest) -> Result<Self, Self::Error> {
        let version = parse_verdict_version(request.version)?;
        let reason = request.reason.ok_or_else(|| {
            ApiProblem::invalid(
                "reason",
                "required",
                message!(messages, "web-api-validation-failed-task-return-reason"),
            )
        })?;
        let reason = TaskReason::try_from(reason).map_err(|error| text_problem("reason", error))?;
        let tag = request
            .tag
            .as_deref()
            .map(TaskReturnTag::try_from)
            .transpose()?;
        let review_revision = parse_review_revision(request.review_revision)?;
        Ok(Self::builder()
            .version(version)
            .reason(reason)
            .tag(tag)
            .review_revision(review_revision)
            .quote(request.quote)
            .build())
    }
}

impl TryFrom<DeclineTaskRequest> for DeclineTaskInput {
    type Error = ApiProblem;

    fn try_from(request: DeclineTaskRequest) -> Result<Self, Self::Error> {
        let version = parse_verdict_version(request.version)?;
        let reason = request.reason.ok_or_else(|| {
            ApiProblem::invalid(
                "reason",
                "required",
                message!(messages, "web-api-validation-failed-task-decline-reason"),
            )
        })?;
        let reason = TaskDeclineReason::try_from(reason.as_str())?;
        if reason == TaskDeclineReason::Duplicate {
            if request
                .of
                .as_deref()
                .map(str::trim)
                .is_none_or(str::is_empty)
            {
                return Err(ApiProblem::invalid(
                    "of",
                    "required",
                    message!(lorebay_core, "core-validation-failed-other-task"),
                ));
            }
        } else if request.of.is_some() {
            return Err(ApiProblem::invalid(
                "of",
                "invalid",
                message!(
                    messages,
                    "web-api-validation-failed-task-decline-duplicate-only"
                ),
            ));
        }
        let review_revision = parse_review_revision(request.review_revision)?;
        Ok(Self::builder()
            .version(version)
            .reason(reason)
            .of(request.of)
            .review_revision(review_revision)
            .quote(request.quote)
            .build())
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review",
    operation_id = "review_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = ReviewTaskRequest,
    responses(
        (status = 200, body = ReviewTaskResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.state_invalid; task.review_open; request.already_decided; space.held", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn review<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ReviewTaskRequest>,
) -> Result<Json<ReviewTaskResponse>, ApiProblem> {
    let input = ReviewTaskInput::try_from(request.clone())?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/review",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::ReviewTask,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let written = write_once(state.library(), call, async |write| {
        let reviewed = review_task(write, &caller, target, input).await?;
        let mut result_ids = vec![reviewed.task_random_id];
        if let Some(request_id) = reviewed.request_id {
            result_ids.push(request_id);
        }
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids,
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((reviewed, outcome))
    })
    .await?;
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) => {
            read_review_outcome(
                state.library(),
                &caller,
                &task_id,
                outcome.result_ids.get(1).copied(),
            )
            .await?
        }
    };
    Ok(Json(result.try_into()?))
}

impl TryFrom<ReviewTaskRequest> for ReviewTaskInput {
    type Error = ApiProblem;

    fn try_from(request: ReviewTaskRequest) -> Result<Self, Self::Error> {
        Ok(Self {
            reviewer: request.reviewer.map(ReviewerRef::IdOrUsername),
        })
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify",
    operation_id = "verify_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("item" = String, Path, description = "The Verified item's key (such as V-1) or ID"),
    ),
    request_body = VerifyTaskRequest,
    responses(
        (status = 200, body = VerifyTaskResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.result_changed; space.held", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn verify<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<VerifyTaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<VerifyTaskRequest>,
) -> Result<Json<VerifyTaskResponse>, ApiProblem> {
    let input = VerifyTaskInput::try_from(request.clone())?;
    let task_path = TaskPath {
        space: path.space,
        task: path.task,
    };
    let (space, task_id, mut ids) = resolve_task_write(&state, &caller, &task_path, key).await?;
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let pinned_item = if key.is_some() {
        let item_id =
            resolve_verified_item_id(state.library(), &caller, target, &path.item, input.version)
                .await?;
        ids.push(item_id);
        Some(item_id.to_string())
    } else {
        None
    };
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/verified/{item}/verify",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::VerifyTask,
        target: CallTarget::Object(TargetKind::Task, &task_id),
    };
    let item_arg = pinned_item.as_deref().unwrap_or(&path.item);
    let written = write_once(state.library(), call, async |write| {
        let verified = verify_task(write, &caller, target, item_arg, input).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![verified.item_id],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((verified, outcome))
    })
    .await?;
    let result = match written {
        Written::First(result) => result,
        Written::Repeated(outcome) => {
            read_verified_item(state.library(), &caller, &task_id, outcome.result_ids[0]).await?
        }
    };
    Ok(Json(result.try_into()?))
}

impl TryFrom<VerifyTaskRequest> for VerifyTaskInput {
    type Error = ApiProblem;

    fn try_from(request: VerifyTaskRequest) -> Result<Self, Self::Error> {
        if request.version.is_some_and(|version| version < 1) {
            return Err(ApiProblem::invalid(
                "version",
                "invalid",
                message!(lorebay_core, "core-validation-failed-positive-version"),
            ));
        }
        let note = request
            .note
            .map(TaskNote::try_from)
            .transpose()
            .map_err(|error| text_problem("note", error))?;
        Ok(Self::builder()
            .pass(request.pass)
            .evidence(request.evidence)
            .note(note)
            .version(request.version)
            .build())
    }
}

fn checkpoint_size(checkpoint: &Checkpoint) -> anyhow::Result<usize> {
    let response = CheckpointResponse::try_from(checkpoint.clone())
        .map_err(|_| anyhow::anyhow!("Checkpoint time is out of range"))?;
    Ok(serde_json::to_string(&response)?.chars().count())
}

fn parse_done_input(request: FinishTaskRequest) -> Result<TaskFinishInput, ApiProblem> {
    let errors: Vec<_> = [
        ("reason", &request.reason),
        ("tried", &request.tried),
        ("needs", &request.needs),
        ("next", &request.next),
    ]
    .into_iter()
    .filter(|(_, value)| value.is_some())
    .map(|(field, _)| {
        InvalidField::builder()
            .field(field)
            .code("invalid")
            .detail(message!(
                messages,
                "web-api-validation-failed-done-forbids-field",
                field = MessageValue::Text(field.to_owned()),
            ))
            .build()
    })
    .collect();
    if !errors.is_empty() {
        return Err(validation_failed(errors).into());
    }
    let result = request.result.map(TaskResultInput::try_from).transpose()?;
    Ok(TaskFinishInput::builder()
        .spend(request.spend)
        .result(result)
        .review(request.review)
        .reviewer(request.reviewer.map(ReviewerRef::IdOrUsername))
        .ending(TaskEnding::Done)
        .build())
}

fn parse_failure_input(request: FinishTaskRequest) -> Result<TaskFinishInput, ApiProblem> {
    let reason = request.reason.ok_or_else(|| {
        ApiProblem::invalid(
            "reason",
            "required",
            message!(messages, "web-api-validation-failed-reason-required"),
        )
    })?;
    let reason = TaskReason::try_from(reason).map_err(|error| text_problem("reason", error))?;
    let tried = parse_optional_note("tried", request.tried)?;
    let needs = parse_optional_note("needs", request.needs)?;
    let next = parse_optional_note("next", request.next)?;
    let result = request.result.map(TaskResultInput::try_from).transpose()?;
    let failure = TaskFailureInput::builder()
        .reason(reason)
        .tried(tried)
        .needs(needs)
        .next(next)
        .build();
    Ok(TaskFinishInput::builder()
        .spend(request.spend)
        .result(result)
        .review(request.review)
        .reviewer(request.reviewer.map(ReviewerRef::IdOrUsername))
        .ending(TaskEnding::Failed(failure))
        .build())
}

fn parse_optional_title(title: Option<String>) -> Result<Option<TaskTitle>, ApiProblem> {
    title
        .map(TaskTitle::try_from)
        .transpose()
        .map_err(|error| text_problem("title", error))
}

fn parse_optional_note(field: &str, value: Option<String>) -> Result<Option<TaskNote>, ApiProblem> {
    value
        .map(TaskNote::try_from)
        .transpose()
        .map_err(|error| text_problem(field, error))
}

struct CancelReasonVisitor;

impl<'de> Visitor<'de> for CancelReasonVisitor {
    type Value = CancelReasonInput;

    fn expecting(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str("a string or cancel reason object")
    }

    fn visit_bool<E: DeError>(self, value: bool) -> Result<Self::Value, E> {
        Ok(CancelReasonInput::Other(Value::Bool(value)))
    }

    fn visit_i64<E: DeError>(self, value: i64) -> Result<Self::Value, E> {
        Ok(CancelReasonInput::Other(Value::Number(value.into())))
    }

    fn visit_u64<E: DeError>(self, value: u64) -> Result<Self::Value, E> {
        Ok(CancelReasonInput::Other(Value::Number(value.into())))
    }

    fn visit_f64<E: DeError>(self, value: f64) -> Result<Self::Value, E> {
        let number =
            Number::from_f64(value).ok_or_else(|| DeError::custom("invalid JSON number"))?;
        Ok(CancelReasonInput::Other(Value::Number(number)))
    }

    fn visit_str<E: DeError>(self, value: &str) -> Result<Self::Value, E> {
        Ok(CancelReasonInput::Person(value.to_owned()))
    }

    fn visit_string<E: DeError>(self, value: String) -> Result<Self::Value, E> {
        Ok(CancelReasonInput::Person(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<Self::Value, A::Error> {
        Vec::<Value>::deserialize(SeqAccessDeserializer::new(seq))
            .map(|items| CancelReasonInput::Other(Value::Array(items)))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
        AgentCancelReasonRequest::deserialize(MapAccessDeserializer::new(map))
            .map(CancelReasonInput::Agent)
    }
}

fn parse_cancel_input(
    caller: &Caller,
    request: &CancelTaskRequest,
) -> Result<CancelTaskInput, ApiProblem> {
    if !caller.is_agent() {
        return parse_person_cancel_input(request);
    }
    let reason = match request.reason.as_ref() {
        None => {
            return Err(ApiProblem::invalid(
                "reason",
                "required",
                message!(messages, "web-api-validation-failed-reason-required"),
            ));
        }
        Some(CancelReasonInput::Agent(reason)) => parse_agent_cancel_reason(reason)?,
        Some(CancelReasonInput::Person(_) | CancelReasonInput::Other(_)) => {
            return Err(ApiProblem::invalid(
                "reason",
                "invalid",
                message!(lorebay_core, "core-validation-failed-agent-cancel-reason"),
            ));
        }
    };
    let side_effects = parse_optional_note("side_effects", request.side_effects.clone())?;
    Ok(CancelTaskInput::builder()
        .reason(reason)
        .side_effects(side_effects)
        .confirm(request.confirm)
        .build())
}

fn parse_person_cancel_input(request: &CancelTaskRequest) -> Result<CancelTaskInput, ApiProblem> {
    let reason = match request.reason.as_ref() {
        None => {
            return Err(ApiProblem::invalid(
                "reason",
                "required",
                message!(messages, "web-api-validation-failed-reason-required"),
            ));
        }
        Some(CancelReasonInput::Person(words)) => {
            TaskReason::try_from(words.clone()).map_err(|error| text_problem("reason", error))?
        }
        Some(CancelReasonInput::Agent(_) | CancelReasonInput::Other(_)) => {
            return Err(ApiProblem::invalid(
                "reason",
                "invalid",
                message!(messages, "web-api-validation-failed-cancel-words-string"),
            ));
        }
    };
    if request.side_effects.is_some() {
        return Err(ApiProblem::invalid(
            "side_effects",
            "invalid",
            message!(lorebay_core, "core-validation-failed-people-side-effects"),
        ));
    }
    Ok(CancelTaskInput::builder()
        .reason(TaskCancelReason::Person(reason))
        .confirm(request.confirm)
        .build())
}

fn parse_agent_cancel_reason(
    reason: &AgentCancelReasonRequest,
) -> Result<TaskCancelReason, ApiProblem> {
    let code = parse_cancel_code(reason.code.as_ref())?;
    let words = parse_cancel_words(reason.words.as_ref())?;
    let of = parse_cancel_duplicate_of(code, reason.of.as_ref())?;
    Ok(TaskCancelReason::Agent { code, words, of })
}

fn parse_cancel_code(value: Option<&Value>) -> Result<TaskCancelCode, ApiProblem> {
    match value {
        None => Err(ApiProblem::invalid(
            "reason.code",
            "required",
            message!(messages, "web-api-validation-failed-cancel-code-required"),
        )),
        Some(Value::String(code)) => TaskCancelCode::try_from(code.as_str()).map_err(Into::into),
        Some(_) => Err(ApiProblem::invalid(
            "reason.code",
            "invalid",
            message!(lorebay_core, "core-validation-failed-cancel-code"),
        )),
    }
}

fn parse_cancel_words(value: Option<&Value>) -> Result<TaskReason, ApiProblem> {
    match value {
        None => Err(ApiProblem::invalid(
            "reason.words",
            "required",
            message!(messages, "web-api-validation-failed-cancel-words-required"),
        )),
        Some(Value::String(words)) => {
            TaskReason::try_from(words.clone()).map_err(|error| text_problem("reason.words", error))
        }
        Some(_) => Err(ApiProblem::invalid(
            "reason.words",
            "invalid",
            message!(messages, "web-api-validation-failed-cancel-words-string"),
        )),
    }
}

fn parse_cancel_duplicate_of(
    code: TaskCancelCode,
    value: Option<&Value>,
) -> Result<Option<String>, ApiProblem> {
    if code != TaskCancelCode::Duplicate {
        return match value {
            None => Ok(None),
            Some(_) => Err(ApiProblem::invalid(
                "reason.of",
                "invalid",
                message!(lorebay_core, "core-validation-failed-cancel-duplicate-only"),
            )),
        };
    }
    match value {
        Some(Value::String(of)) if !of.trim().is_empty() => Ok(Some(of.clone())),
        None | Some(Value::String(_)) => Err(ApiProblem::invalid(
            "reason.of",
            "required",
            message!(lorebay_core, "core-validation-failed-other-task"),
        )),
        Some(_) => Err(ApiProblem::invalid(
            "reason.of",
            "invalid",
            message!(lorebay_core, "core-validation-failed-other-task"),
        )),
    }
}

fn present_non_null<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Value>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    if value.is_null() {
        return Err(DeError::invalid_type(Unexpected::Unit, &"a non-null value"));
    }
    Ok(Some(value))
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReviewTaskResponse {
    outcome: WriteOutcome,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    person_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    title: String,
    version: i64,
    review: ApiTaskReviewState,
    review_words: String,
    #[schema(required = true)]
    review_reason: Option<String>,
    #[schema(required = true)]
    request: Option<lorebay_core::RequestRead<PersonRequestResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    say: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    address: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskWriteResponse {
    outcome: WriteOutcome,
    #[serde(flatten)]
    read: TaskResponse,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    say: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    address: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

impl TryFrom<TaskWrite> for TaskWriteResponse {
    type Error = ApiProblem;
    fn try_from(written: TaskWrite) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: WriteOutcome::Done,
            read: written.read.try_into()?,
            say: written.say,
            address: written.address,
            removed: written.removed,
        })
    }
}

fn task_record(id: &str) -> Result<Uuid, ApiProblem> {
    decode_task_id(id).ok_or_else(|| anyhow::anyhow!("Invalid task identity").into())
}

pub(crate) async fn resolve_task_write<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    path: &TaskPath,
    key: Option<IdempotencyKey>,
) -> Result<(String, String, Vec<Uuid>), ApiProblem> {
    if key.is_none() {
        return Ok((
            path.space.clone(),
            path.task.expose().to_owned(),
            Vec::new(),
        ));
    }
    let read = read_task(
        state.library(),
        caller,
        &path.space,
        path.task.expose(),
        None,
    )
    .await?;
    let task = read.task.task_id.expose().to_owned();
    let ids = vec![
        Uuid::parse_str(&read.space.id).map_err(anyhow::Error::from)?,
        task_record(&task)?,
    ];
    Ok((read.space.id, task, ids))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/suggestions", operation_id = "suggest_task",
    params(("namespace" = String, Path), ("space" = String, Path), ("task" = String, Path)),
    request_body = lorebay_core::SuggestTaskInput,
    responses((status = 201, body = WriteResult<lorebay_core::Suggestion>), (status = 403, description = "access.role_not_allowed; request.relay_not_allowed"), (status = 409, description = "task.state_invalid"), (status = 422, description = "validation.failed"), (status = 429, description = "suggestion.too_many"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn suggest<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<lorebay_core::SuggestTaskInput>,
) -> Result<(StatusCode, Json<WriteResult<lorebay_core::Suggestion>>), ApiProblem> {
    if !state
        .library()
        .settings()
        .released
        .contains(lorebay_core::SUGGESTIONS_SURFACE)
    {
        return Err(lorebay_core::SuggestionError::Unsupported.into());
    }
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let keyed = keyed_write(
        &caller,
        key,
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/suggestions",
            ids,
        ),
        Some(&input),
    )?;
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::SuggestTask,
        target: target.into(),
    };
    let suggestion = match write_once(state.library(), call, async |write| {
        let sent = lorebay_core::suggest_task(write, &caller, target, input).await?;
        let outcome = RecordedOutcome {
            status: 201,
            result_ids: vec![Uuid::parse_str(&sent.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((sent, outcome))
    })
    .await?
    {
        Written::First(sent) => sent,
        Written::Repeated(outcome) => {
            repeated_suggestion(state.library(), &caller, &path, &outcome).await?
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(suggestion))))
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SuggestionPath {
    pub(crate) space: String,
    pub(crate) suggestion: String,
}

#[derive(Clone)]
enum SuggestionAction {
    Address(lorebay_core::AddressSuggestionInput),
    Decline(lorebay_core::DeclineSuggestionInput),
    ReadBack(lorebay_core::ReadBackSuggestionInput),
    Withdraw,
}

impl SuggestionAction {
    fn operation_and_route(&self) -> (WriteOperation, &'static str) {
        match self {
            Self::Address(_) => (
                WriteOperation::AddressSuggestion,
                "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/address",
            ),
            Self::Decline(_) => (
                WriteOperation::DeclineSuggestion,
                "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/decline",
            ),
            Self::ReadBack(_) => (
                WriteOperation::ReadBackSuggestion,
                "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/read-back",
            ),
            Self::Withdraw => (
                WriteOperation::WithdrawSuggestion,
                "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/withdraw",
            ),
        }
    }

    fn keyed_body(&self) -> Result<Option<serde_json::Value>, ApiProblem> {
        match self {
            Self::Address(input) => Ok(Some(
                serde_json::to_value(input).map_err(anyhow::Error::from)?,
            )),
            Self::Decline(input) => Ok(Some(
                serde_json::to_value(input).map_err(anyhow::Error::from)?,
            )),
            Self::ReadBack(input) => Ok(Some(
                serde_json::to_value(input).map_err(anyhow::Error::from)?,
            )),
            Self::Withdraw => Ok(None),
        }
    }

    async fn apply(
        self,
        write: &mut lorebay_core::Write<'_>,
        caller: &Caller,
        target: lorebay_core::SuggestionTarget<'_>,
    ) -> Result<RequestRead<lorebay_core::Suggestion>, ApiProblem> {
        Ok(match self {
            Self::Address(input) => {
                lorebay_core::address_suggestion(write, caller, target, input).await?
            }
            Self::Decline(input) => {
                lorebay_core::decline_suggestion(write, caller, target, input).await?
            }
            Self::ReadBack(input) => {
                lorebay_core::read_back_suggestion(write, caller, target, input).await?
            }
            Self::Withdraw => lorebay_core::withdraw_suggestion(write, caller, target).await?,
        })
    }
}

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(untagged)]
pub(crate) enum SuggestionActionResponse {
    Full {
        outcome: WriteOutcome,
        #[serde(flatten)]
        suggestion: Box<lorebay_core::Suggestion>,
    },
    // The receipt's fixed field count keeps the OpenAPI forms disjoint.
    #[schema(max_properties = 3)]
    Notice {
        outcome: WriteOutcome,
        say: String,
        address: String,
    },
}

impl From<RequestRead<lorebay_core::Suggestion>> for SuggestionActionResponse {
    fn from(read: RequestRead<lorebay_core::Suggestion>) -> Self {
        match read {
            RequestRead::Full(suggestion) => Self::Full {
                outcome: WriteOutcome::Done,
                suggestion: Box::new(suggestion),
            },
            RequestRead::Waiting { say, address } => Self::Notice {
                outcome: WriteOutcome::Done,
                say,
                address,
            },
        }
    }
}

async fn resolve_suggestion_write<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &SuggestionPath,
    key: Option<IdempotencyKey>,
    operation: WriteOperation,
) -> Result<(String, String, Vec<Uuid>), ApiProblem> {
    if key.is_none() {
        return Ok((path.space.clone(), path.suggestion.clone(), Vec::new()));
    }
    let target = lorebay_core::SuggestionTarget {
        path_space: Some(&path.space),
        suggestion_id: &path.suggestion,
    };
    let (space, suggestion_id) =
        lorebay_core::resolve_suggestion_ids(state.library(), caller, target).await?;
    let space = resolve_write_space(state.library(), caller, &space, operation).await?;
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        Uuid::parse_str(&suggestion_id).map_err(anyhow::Error::from)?,
    ];
    Ok((space, suggestion_id, ids))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/withdraw", operation_id = "withdraw_suggestion",
    params(("namespace" = String, Path), ("space" = String, Path), ("suggestion" = String, Path)),
    responses((status = 200, body = SuggestionActionResponse), (status = 403, description = "access.role_not_allowed; request.relay_not_allowed"), (status = 404, description = "not_found.generic"), (status = 409, description = "suggestion.already_picked_up; suggestion.state_invalid; space.held"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn withdraw_suggestion<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SuggestionPath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<SuggestionActionResponse>, ApiProblem> {
    let suggestion =
        run_suggestion_action(&state, &caller, &path, key, SuggestionAction::Withdraw).await?;
    Ok(Json(suggestion))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/address", operation_id = "address_suggestion",
    params(("namespace" = String, Path), ("space" = String, Path), ("suggestion" = String, Path)),
    request_body = lorebay_core::AddressSuggestionInput,
    responses((status = 200, body = SuggestionActionResponse), (status = 403, description = "suggestion.not_recipient"), (status = 404, description = "not_found.generic"), (status = 409, description = "suggestion.state_invalid; space.held"), (status = 422, description = "validation.failed"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn address_suggestion<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SuggestionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<lorebay_core::AddressSuggestionInput>,
) -> Result<Json<SuggestionActionResponse>, ApiProblem> {
    let suggestion = run_suggestion_action(
        &state,
        &caller,
        &path,
        key,
        SuggestionAction::Address(input),
    )
    .await?;
    Ok(Json(suggestion))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/decline", operation_id = "decline_suggestion",
    params(("namespace" = String, Path), ("space" = String, Path), ("suggestion" = String, Path)),
    request_body = lorebay_core::DeclineSuggestionInput,
    responses((status = 200, body = SuggestionActionResponse), (status = 403, description = "suggestion.not_recipient"), (status = 404, description = "not_found.generic"), (status = 409, description = "suggestion.state_invalid; space.held"), (status = 422, description = "validation.failed"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn decline_suggestion<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SuggestionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<lorebay_core::DeclineSuggestionInput>,
) -> Result<Json<SuggestionActionResponse>, ApiProblem> {
    let suggestion = run_suggestion_action(
        &state,
        &caller,
        &path,
        key,
        SuggestionAction::Decline(input),
    )
    .await?;
    Ok(Json(suggestion))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/read-back", operation_id = "read_back_suggestion",
    params(("namespace" = String, Path), ("space" = String, Path), ("suggestion" = String, Path)),
    request_body = lorebay_core::ReadBackSuggestionInput,
    responses((status = 200, body = SuggestionActionResponse), (status = 403, description = "suggestion.not_recipient"), (status = 404, description = "not_found.generic"), (status = 409, description = "suggestion.state_invalid; space.held"), (status = 422, description = "validation.failed"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn read_back_suggestion<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SuggestionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<lorebay_core::ReadBackSuggestionInput>,
) -> Result<Json<SuggestionActionResponse>, ApiProblem> {
    let suggestion = run_suggestion_action(
        &state,
        &caller,
        &path,
        key,
        SuggestionAction::ReadBack(input),
    )
    .await?;
    Ok(Json(suggestion))
}

#[utoipa::path(post, path = "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/correct", operation_id = "correct_suggestion",
    params(("namespace" = String, Path), ("space" = String, Path), ("suggestion" = String, Path)),
    request_body = lorebay_core::CorrectSuggestionInput,
    responses((status = 201, body = WriteResult<lorebay_core::Suggestion>), (status = 403, description = "access.role_not_allowed; request.relay_not_allowed"), (status = 404, description = "not_found.generic"), (status = 409, description = "suggestion.state_invalid; goal.state_invalid; space.held"), (status = 422, description = "validation.failed"), (status = 429, description = "suggestion.too_many"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn correct_suggestion<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SuggestionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(input): ApiJson<lorebay_core::CorrectSuggestionInput>,
) -> Result<(StatusCode, Json<WriteResult<lorebay_core::Suggestion>>), ApiProblem> {
    if !state
        .library()
        .settings()
        .released
        .contains(lorebay_core::SUGGESTIONS_SURFACE)
    {
        return Err(lorebay_core::SuggestionError::Unsupported.into());
    }
    let (space, suggestion_id, ids) = resolve_suggestion_write(
        &state,
        &caller,
        &path,
        key,
        WriteOperation::CorrectSuggestion,
    )
    .await?;
    let keyed = keyed_write(
        &caller,
        key,
        (
            "POST",
            "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/correct",
            ids,
        ),
        Some(&input),
    )?;
    let target = lorebay_core::SuggestionTarget {
        path_space: Some(&space),
        suggestion_id: &suggestion_id,
    };
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::CorrectSuggestion,
        target: target.into(),
    };
    let suggestion = match write_once(state.library(), call, async |write| {
        let sent = lorebay_core::correct_suggestion(write, &caller, target, input).await?;
        let outcome = RecordedOutcome {
            status: 201,
            result_ids: vec![Uuid::parse_str(&sent.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((sent, outcome))
    })
    .await?
    {
        Written::First(sent) => sent,
        Written::Repeated(outcome) => {
            read_repeated_suggestion(state.library(), &caller, &space, &outcome).await?
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(suggestion))))
}

pub(crate) async fn read_repeated_suggestion(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    space: &str,
    outcome: &RecordedOutcome,
) -> Result<lorebay_core::Suggestion, ApiProblem> {
    let id = outcome
        .result_ids
        .first()
        .ok_or_else(ApiProblem::not_found)?
        .to_string();
    match lorebay_core::read_suggestion(
        state,
        caller,
        lorebay_core::SuggestionTarget {
            path_space: Some(space),
            suggestion_id: &id,
        },
    )
    .await?
    {
        RequestRead::Full(sent) => Ok(sent),
        RequestRead::Waiting { .. } => Err(ApiProblem::not_found()),
    }
}

async fn run_suggestion_action<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &SuggestionPath,
    key: Option<IdempotencyKey>,
    action: SuggestionAction,
) -> Result<SuggestionActionResponse, ApiProblem> {
    if !state
        .library()
        .settings()
        .released
        .contains(lorebay_core::SUGGESTIONS_SURFACE)
    {
        return Err(lorebay_core::SuggestionError::Unsupported.into());
    }
    let (operation, route) = action.operation_and_route();
    let (space, suggestion_id, ids) =
        resolve_suggestion_write(state, caller, path, key, operation).await?;
    let resolved_id = ids.get(1).copied();
    let body = action.keyed_body()?;
    let keyed = keyed_write(caller, key, ("POST", route, ids), body.as_ref())?;
    let target = lorebay_core::SuggestionTarget {
        path_space: Some(&space),
        suggestion_id: &suggestion_id,
    };
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation,
        target: target.into(),
    };
    match write_once(state.library(), call, async |write| {
        let updated = action.clone().apply(write, caller, target).await?;
        let outcome = RecordedOutcome {
            status: 200,
            result_ids: resolved_id.into_iter().collect(),
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((updated, outcome))
    })
    .await?
    {
        Written::First(updated) => Ok(updated.into()),
        Written::Repeated(outcome) => {
            let id = outcome
                .result_ids
                .first()
                .ok_or_else(ApiProblem::not_found)?
                .to_string();
            Ok(lorebay_core::read_suggestion(
                state.library(),
                caller,
                lorebay_core::SuggestionTarget {
                    path_space: Some(&path.space),
                    suggestion_id: &id,
                },
            )
            .await?
            .into())
        }
    }
}

#[utoipa::path(get, path = "/v1/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}", operation_id = "get_suggestion",
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path, description = "The space's slug or ID"), ("suggestion" = String, Path, description = "The suggestion's key or ID")),
    responses((status = 200, body = RequestRead<lorebay_core::Suggestion>), (status = 404, description = "not_found.generic"), (status = 501, description = "server.feature_unsupported")))]
pub(crate) async fn get_suggestion<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SuggestionPath>,
) -> Result<Json<RequestRead<lorebay_core::Suggestion>>, ApiProblem> {
    Ok(Json(
        lorebay_core::read_suggestion(
            state.library(),
            &caller,
            lorebay_core::SuggestionTarget {
                path_space: Some(&path.space),
                suggestion_id: &path.suggestion,
            },
        )
        .await?,
    ))
}

fn suggestion_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}",
            get(get_suggestion::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/suggestions",
            post(suggest::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/withdraw",
            post(withdraw_suggestion::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/address",
            post(address_suggestion::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/decline",
            post(decline_suggestion::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/read-back",
            post(read_back_suggestion::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/suggestions/{suggestion}/correct",
            post(correct_suggestion::<S>),
        )
}

async fn repeated_suggestion(
    state: &lorebay_core::LibraryState,
    caller: &Caller,
    path: &TaskPath,
    outcome: &RecordedOutcome,
) -> Result<lorebay_core::Suggestion, ApiProblem> {
    let read = read_task(state, caller, &path.space, path.task.expose(), None).await?;
    read.suggestions
        .into_iter()
        .filter_map(|item| match item {
            RequestRead::Full(sent) => Some(sent),
            RequestRead::Waiting { .. } => None,
        })
        .find(|sent| {
            outcome
                .result_ids
                .first()
                .is_some_and(|id| id.to_string() == sent.id)
        })
        .ok_or_else(ApiProblem::not_found)
}
