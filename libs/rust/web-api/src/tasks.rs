use std::fmt::{self, Formatter};

use axum::extract::{FromRequestParts, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::{get, post};
use axum::{Json, Router};
use lorebay_core::{
    AgentFile, AgentFileRole, Caller, CallerError, CancelTaskInput, Checkpoint, CheckpointAdded,
    CheckpointSteps, CreatedTask, LatestCheckpoint, NamespaceTaskSummary, NewCheckpoint,
    PageOptions, ParentTask, SpaceIdentity, TargetKind, TaskCancelCode, TaskCancelReason,
    TaskCancellation, TaskChanges, TaskClaim, TaskEnding, TaskFailure, TaskFailureInput,
    TaskFailureSource, TaskFilters, TaskFinishInput, TaskFlag, TaskGroup, TaskGroupPage,
    TaskGroupQuery, TaskGroups, TaskInclude, TaskKeyword, TaskNote, TaskRead, TaskReason,
    TaskResult, TaskResultVersion, TaskState, TaskSummary, TaskTarget, TaskTextError, TaskTitle,
    TaskWrite, TenantError, add_checkpoint, cancel_task, change_task, claim_task, create_task,
    decode_task_id, encode_task_id, finish_task, list_namespace_tasks, list_task_groups, plan_task,
    read_checkpoint, read_outline, read_task, read_task_by_id, renew_task_claim,
};
use lorebay_core::{CallTarget, WriteCall, WriteOperation, Written, write_once};
use lorebay_http::WriteOutcome;
use lorebay_http::WriteResult;
use lorebay_http::{ApiTime, Page, PageQuery, malformed, validation_failed};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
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
use crate::extract::{
    ApiJson, ApiPath, ApiQuery, NamespaceCaller, NamespaceScopeCaller, OptionalApiJson,
    check_departure_notice,
};
use crate::files::LinkRecordResponse;
use crate::idempotency::{keyed_write, resolve_write_space};
use crate::pagination::{api_page, page_options};
use crate::problems::{ApiProblem, text_problem};
use crate::spaces::{AgentIdentityResponse, SpacePath};
use crate::times::{api_time, optional_time};

const DEFAULT_TASK_PAGE_LIMIT: u8 = 20;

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
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddCheckpointRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(required = true, nullable = false)]
    headline: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    steps: Option<CheckpointStepsRequest>,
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

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct TaskResultRequest {
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    headline: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[schema(nullable = false)]
    body: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ClaimTaskRequest {
    #[serde(default)]
    #[builder(default = false)]
    renew: bool,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    #[builder(default = None)]
    session_id: Option<String>,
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
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct FinishTaskRequest {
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

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListTasksQuery {
    person: Option<String>,
    agent: Option<String>,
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
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[into_params(parameter_in = Query)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReadTaskQuery {
    #[serde(default)]
    include_outline: bool,
    #[serde(default)]
    include_results: bool,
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
#[serde(rename_all = "lowercase")]
pub(crate) enum ApiTaskState {
    Canceled,
    Done,
    Failed,
    Planned,
    Waiting,
    Working,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultResponse {
    #[schema(required = true)]
    headline: Option<String>,
    body: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskFailureResponse {
    reason: String,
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
    title: String,
    key: String,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ParentTaskResponse {
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
}

impl From<ParentTask> for ParentTaskResponse {
    fn from(parent: ParentTask) -> Self {
        Self {
            task_id: parent.task_id,
            key: parent.key,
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
    flags: Vec<TaskFlag>,
    #[schema(required = true)]
    parent: Option<ParentTaskResponse>,
    key: String,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    title: String,
    state: ApiTaskState,
    person: String,
    #[schema(required = true)]
    agent_id: Option<String>,
    agent_name: Option<String>,
    #[schema(required = true)]
    holder_id: Option<String>,
    holder: Option<String>,
    #[schema(required = true)]
    state_reason: Option<String>,
    #[schema(required = true)]
    planner: Option<String>,
    #[schema(required = true)]
    planner_agent_id: Option<String>,
    planner_agent_name: Option<String>,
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

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskGroupsResponse {
    /// Tasks in group order, up to the page limit in each group.
    items: Vec<SpaceTaskSummaryResponse>,
    /// The next page of a group read, or null.
    #[schema(required = true)]
    next_cursor: Option<String>,
    /// Present on the first read only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    groups: Option<Vec<TaskGroupResponse>>,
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
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskSpaceResponse {
    id: String,
    slug: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResponse {
    waiting_requests: Vec<TaskWaitingRequestResponse>,
    space: TaskSpaceResponse,
    #[serde(flatten)]
    summary: SpaceTaskSummaryResponse,
    #[schema(required = true)]
    state_changed_by: Option<String>,
    #[schema(required = true)]
    state_changed_agent_id: Option<String>,
    state_changed_agent_name: Option<String>,
    #[schema(required = true)]
    result: Option<TaskResultResponse>,
    result_version: i64,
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
    files: Vec<AgentFileResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    outline: Option<Page<CheckpointResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    results: Option<Page<TaskResultVersionResponse>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointResponse {
    id: String,
    at: ApiTime,
    agent: AgentIdentityResponse,
    headline: String,
    #[schema(required = true)]
    body: Option<String>,
    #[schema(required = true)]
    steps: Option<CheckpointStepsResponse>,
    chapter: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointAddedResponse {
    outcome: WriteOutcome,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    key: String,
    title: String,
    checkpoint: CheckpointResponse,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultVersionResponse {
    version: i64,
    result: TaskResultResponse,
    person: String,
    agent_id: String,
    agent_name: String,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileResponse {
    id: String,
    key: String,
    agent_id: String,
    agent_name: String,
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
    link: Option<LinkRecordResponse>,
    created_at: ApiTime,
    completed_at: ApiTime,
}

impl From<AgentFileRole> for ApiAgentFileRole {
    fn from(role: AgentFileRole) -> Self {
        match role {
            AgentFileRole::Requested => Self::Requested,
            AgentFileRole::Supporting => Self::Supporting,
        }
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

impl From<TaskResult> for TaskResultResponse {
    fn from(result: TaskResult) -> Self {
        Self::builder()
            .headline(result.headline().map(str::to_owned))
            .body(result.body().to_owned())
            .build()
    }
}

impl From<TaskFailure> for TaskFailureResponse {
    fn from(failure: TaskFailure) -> Self {
        Self::builder()
            .reason(failure.reason)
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

impl TryFrom<TaskResultRequest> for TaskResult {
    type Error = ApiProblem;

    fn try_from(request: TaskResultRequest) -> Result<Self, Self::Error> {
        Self::try_new(request.headline, request.body).map_err(ApiProblem::from)
    }
}

impl TryFrom<ChangeTaskRequest> for TaskChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeTaskRequest) -> Result<Self, Self::Error> {
        let title = parse_optional_title(request.title)?;
        let result = request.result.map(TaskResult::try_from).transpose()?;
        let changes = Self::builder()
            .title(title)
            .state(None::<TaskState>)
            .result(result)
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
                "Send `done` or `failed`.",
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
        let Query(values) = Query::<Vec<(String, String)>>::from_request_parts(parts, state)
            .await
            .map_err(|_| ApiProblem::from(malformed()))?;
        if values.iter().any(|(key, _)| key == "own_open") {
            return Err(ApiProblem::invalid(
                "own_open",
                "invalid",
                "Use `own` instead of `own_open`.",
            ));
        }
        let ApiQuery(query) = ApiQuery::<Self>::from_request_parts(parts, state).await?;
        Ok(query)
    }
}

impl TryFrom<ListTasksQuery> for TaskGroupQuery {
    type Error = ApiProblem;

    fn try_from(query: ListTasksQuery) -> Result<Self, Self::Error> {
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
            .state(state)
            .own(query.own)
            .claimable(query.claimable)
            .keyword(keyword)
            .build();
        filters.validate()?;
        let group = query
            .group
            .as_deref()
            .map(TaskGroup::try_from)
            .transpose()?;
        Ok(Self::builder().filters(filters).group(group).build())
    }
}

impl ReadTaskQuery {
    fn include(&self, page: &PageQuery) -> Result<Option<TaskInclude>, ApiProblem> {
        match (self.include_outline, self.include_results) {
            (true, true) => Err(ApiProblem::invalid(
                "include_results",
                "invalid",
                "Send `include_outline` or `include_results`, not both.",
            )),
            (true, false) => Ok(Some(TaskInclude::Outline(page_options(page)))),
            (false, true) => Ok(Some(TaskInclude::Results(page_options(page)))),
            (false, false) if page.cursor().is_some() => Err(ApiProblem::invalid(
                "cursor",
                "invalid",
                "Send a cursor with `include_outline` or `include_results`.",
            )),
            (false, false) => Ok(None),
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
            .key(task.key)
            .task_id(task.task_id)
            .title(task.task_title)
            .removed(task.removed)
            .build())
    }
}

impl TryFrom<TaskSummary> for TaskSummaryResponse {
    type Error = ApiProblem;

    fn try_from(task: TaskSummary) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .claim(task.claim.map(TryInto::try_into).transpose()?)
            .flags(task.flags)
            .parent(task.parent.map(Into::into))
            .key(task.key)
            .task_id(task.task_id)
            .title(task.title)
            .state(task.state)
            .person(task.person)
            .agent_id(task.agent_id)
            .agent_name(task.agent_name)
            .holder_id(task.holder_id)
            .holder(task.holder)
            .state_reason(task.state_reason)
            .planner(task.planner)
            .planner_agent_id(task.planner_agent_id)
            .planner_agent_name(task.planner_agent_name)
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

impl TryFrom<TaskGroups> for TaskGroupsResponse {
    type Error = ApiProblem;

    fn try_from(page: TaskGroups) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .items(
                page.items
                    .into_iter()
                    .map(SpaceTaskSummaryResponse::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
            )
            .next_cursor(page.next_cursor)
            .groups(page.groups.map(|groups| {
                groups
                    .into_iter()
                    .map(TaskGroupResponse::from)
                    .collect::<Vec<_>>()
            }))
            .build())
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

impl From<SpaceIdentity> for TaskSpaceResponse {
    fn from(space: SpaceIdentity) -> Self {
        Self {
            id: space.id,
            slug: space.slug,
            name: space.name,
        }
    }
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskWaitingPersonResponse {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskWaitingRequestResponse {
    id: String,
    key: String,
    kind: String,
    #[schema(required = true)]
    waits_on: Option<TaskWaitingPersonResponse>,
    asked_at: ApiTime,
}

impl From<lorebay_core::TaskWaitingRequest> for TaskWaitingRequestResponse {
    fn from(request: lorebay_core::TaskWaitingRequest) -> Self {
        Self {
            id: request.id,
            key: request.key,
            kind: request.kind,
            asked_at: request.asked_at,
            waits_on: request.waits_on.map(|person| TaskWaitingPersonResponse {
                id: person.id,
                name: person.name,
            }),
        }
    }
}

impl TryFrom<TaskRead> for TaskResponse {
    type Error = ApiProblem;

    fn try_from(read: TaskRead) -> Result<Self, Self::Error> {
        let task = read.task;
        let flags = task.flags.clone();
        let mut summary = TaskSummary::from(task.clone());
        summary.flags = flags;
        Ok(Self::builder()
            .waiting_requests(
                read.waiting_requests
                    .into_iter()
                    .map(TaskWaitingRequestResponse::from)
                    .collect::<Vec<_>>(),
            )
            .space(TaskSpaceResponse::from(read.space))
            .state_changed_by(task.state_changed_by.clone())
            .state_changed_agent_id(task.state_changed_agent_id.clone())
            .state_changed_agent_name(task.state_changed_agent_name.clone())
            .result(task.result.clone().map(TaskResultResponse::from))
            .result_version(task.result_version)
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
            .summary(SpaceTaskSummaryResponse::try_from(summary)?)
            .files(
                read.files
                    .into_iter()
                    .map(AgentFileResponse::try_from)
                    .collect::<Result<Vec<_>, _>>()?,
            )
            .outline(read.outline.map(api_page).transpose()?)
            .results(read.results.map(api_page).transpose()?)
            .build())
    }
}

impl TryFrom<Checkpoint> for CheckpointResponse {
    type Error = ApiProblem;

    fn try_from(checkpoint: Checkpoint) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(checkpoint.id)
            .at(api_time(checkpoint.at)?)
            .agent(
                AgentIdentityResponse::builder()
                    .id(checkpoint.agent.id)
                    .name(checkpoint.agent.name)
                    .build(),
            )
            .headline(checkpoint.headline)
            .body(checkpoint.body)
            .steps(checkpoint.steps.map(Into::into))
            .chapter(checkpoint.chapter)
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
            .title(checkpoint.title)
            .checkpoint(CheckpointResponse::try_from(checkpoint.checkpoint)?)
            .removed(checkpoint.removed)
            .build())
    }
}

impl TryFrom<TaskResultVersion> for TaskResultVersionResponse {
    type Error = ApiProblem;

    fn try_from(version: TaskResultVersion) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .version(version.version)
            .result(TaskResultResponse::from(version.result))
            .person(version.person)
            .agent_id(version.agent_id)
            .agent_name(version.agent_name)
            .created_at(api_time(version.created_at)?)
            .build())
    }
}

impl TryFrom<AgentFile> for AgentFileResponse {
    type Error = ApiProblem;

    fn try_from(file: AgentFile) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(file.id)
            .key(file.key)
            .agent_id(file.agent_id)
            .agent_name(file.agent_name)
            .file_name(file.file_name)
            .summary(file.summary)
            .role(file.role.map(Into::into))
            .text(file.text)
            .size(file.size)
            .scanned(file.scanned)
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
        ("namespace" = String, Path, description = "The namespace's slug"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<NamespaceTaskSummaryResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended; agent_sign_in.ended", body = ProblemDocument, content_type = "application/problem+json",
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
    description = "Lists tasks in groups. The limit defaults to 20 per group.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        PageQuery,
        ListTasksQuery,
    ),
    responses(
        (status = 200, body = TaskGroupsResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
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
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    query: ListTasksQuery,
    page: PageQuery,
) -> Result<Json<TaskGroupsResponse>, ApiProblem> {
    let options = PageOptions::builder()
        .page_size(u64::from(page.limit_or(DEFAULT_TASK_PAGE_LIMIT)))
        .cursor(page.cursor().map(str::to_owned))
        .build();
    let page = list_task_groups(
        state.library(),
        &caller,
        &path.space,
        options,
        query.try_into()?,
    )
    .await?;
    Ok(Json(page.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks",
    operation_id = "create_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
    ),
    request_body = CreateTaskRequest,
    responses(
        (status = 201, body = CreatedTaskResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.claim_lapsed; task.not_holder; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
    let (parent, title) = (request.parent.clone(), request.clone().try_into()?);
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
    let task = match write_once(state.library(), call, async |write| {
        let task = if let Some(parent) = parent.as_deref() {
            plan_task(write, &caller, &space, parent, title).await?
        } else {
            create_task(write, &caller, &space, title).await?
        };
        let outcome = RecordedOutcome {
            status: 201_u16,
            result_ids: vec![task_record(task.task_id.expose())?],
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?
    {
        Written::First(task) => task,
        Written::Repeated(outcome) => {
            let id = encode_task_id(outcome.result_ids[0]);
            let read = read_task_by_id(state.library(), &caller, &id, None).await?;
            CreatedTask {
                claim: read.task.claim,
                parent: read.task.parent,
                task_title: read.task.title,
                key: read.task.key,
                task_id: read.task.task_id,
                removed: Vec::new(),
            }
        }
    };
    Ok((StatusCode::CREATED, Json(task.try_into()?)))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    operation_id = "get_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        PageQuery,
        ReadTaskQuery,
    ),
    responses(
        (status = 200, body = TaskResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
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
    page: PageQuery,
    ApiQuery(query): ApiQuery<ReadTaskQuery>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let include = query.include(&page)?;
    let task = read_task(
        state.library(),
        &caller,
        &path.space,
        path.task.expose(),
        include,
    )
    .await?;
    Ok(Json(task.try_into()?))
}

#[utoipa::path(
    patch,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}",
    operation_id = "change_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = ChangeTaskRequest,
    responses(
        (status = 200, body = TaskWriteResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.claim_lapsed; task.not_holder; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ChangeTaskRequest>,
) -> Result<Json<TaskWriteResponse>, ApiProblem> {
    let changes: TaskChanges = request.clone().try_into()?;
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
    let written = write_once(state.library(), call, async |write| {
        let task = change_task(write, &caller, target, changes).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![task_record(task.read.task.task_id.expose())?],
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => TaskWrite {
            read: read_task_by_id(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                None,
            )
            .await?,
            removed: Vec::new(),
        },
    };
    Ok(Json(task.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
    operation_id = "claim_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = Option<ClaimTaskRequest>,
    responses(
        (status = 200, body = WriteResult<TaskResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.held; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn claim<S: WebApiState>(
    State(state): State<S>,
    NamespaceScopeCaller(caller): NamespaceScopeCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    OptionalApiJson(request): OptionalApiJson<ClaimTaskRequest>,
) -> Result<Json<WriteResult<TaskResponse>>, ApiProblem> {
    let caller = prepare_claim_caller(&state, caller, &request).await?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
        ids,
    );
    let digest = request.renew.then_some(ClaimRenewDigest { renew: true });
    let keyed = keyed_write(&caller, key, call, digest.as_ref())?;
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
        let task = if request.renew {
            renew_task_claim(write, &caller, target).await?
        } else {
            claim_task(write, &caller, target).await?
        };
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![
                decode_task_id(task.task.task_id.expose())
                    .ok_or_else(|| anyhow::anyhow!("Invalid task identity"))?,
            ],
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

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints",
    operation_id = "add_checkpoint",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = AddCheckpointRequest,
    responses(
        (status = 201, body = CheckpointAddedResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.claim_lapsed; task.not_holder; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn append_checkpoint<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<AddCheckpointRequest>,
) -> Result<(StatusCode, Json<CheckpointAddedResponse>), ApiProblem> {
    let changes = request.clone().try_into()?;
    caller.agent()?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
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
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: &task_id,
    };
    let written = write_once(state.library(), call, async |write| {
        let checkpoint = add_checkpoint(write, &caller, target, changes).await?;
        let outcome = RecordedOutcome {
            status: 201_u16,
            result_ids: vec![
                task_record(checkpoint.task_id.expose())?,
                Uuid::parse_str(&checkpoint.checkpoint.id).map_err(anyhow::Error::from)?,
            ],
        };
        Ok::<_, ApiProblem>((checkpoint, outcome))
    })
    .await?;
    let checkpoint = match written {
        Written::First(checkpoint) => checkpoint,
        Written::Repeated(outcome) => {
            read_checkpoint(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                &outcome.result_ids[1].to_string(),
            )
            .await?
        }
    };
    Ok((StatusCode::CREATED, Json(checkpoint.try_into()?)))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
    operation_id = "get_task_outline",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        PageQuery,
    ),
    responses(
        (status = 200, body = Page<CheckpointResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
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
    page: PageQuery,
) -> Result<Json<Page<CheckpointResponse>>, ApiProblem> {
    let page = read_outline(
        state.library(),
        &caller,
        &path.space,
        path.task.expose(),
        page_options(&page),
    )
    .await?;
    Ok(Json(api_page(page)?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish",
    operation_id = "finish_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = FinishTaskRequest,
    responses(
        (status = 200, body = TaskWriteResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.claim_lapsed; task.not_holder; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
pub(crate) async fn finish<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<FinishTaskRequest>,
) -> Result<Json<TaskWriteResponse>, ApiProblem> {
    let changes: TaskFinishInput = request.clone().try_into()?;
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
    let written = write_once(state.library(), call, async |write| {
        let task = finish_task(write, &caller, target, changes).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![task_record(task.read.task.task_id.expose())?],
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => TaskWrite {
            read: read_task_by_id(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                None,
            )
            .await?,
            removed: Vec::new(),
        },
    };
    Ok(Json(task.try_into()?))
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
    operation_id = "cancel_task",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
    ),
    request_body = CancelTaskRequest,
    responses(
        (status = 200, body = TaskWriteResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.claim_lapsed; task.not_abandoned; task.not_holder; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
        };
        Ok::<_, ApiProblem>((task, outcome))
    })
    .await?;
    let task = match written {
        Written::First(task) => task,
        Written::Repeated(outcome) => TaskWrite {
            read: read_task_by_id(
                state.library(),
                &caller,
                &encode_task_id(outcome.result_ids[0]),
                None,
            )
            .await?,
            removed: Vec::new(),
        },
    };
    Ok(Json(task.try_into()?))
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/namespaces/{namespace}/tasks", get(list_namespace::<S>))
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks",
            get(list::<S>).post(create::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}",
            get(read::<S>).patch(change::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
            post(claim::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/checkpoints",
            post(append_checkpoint::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/outline",
            get(outline::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/finish",
            post(finish::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/tasks/{task}/cancel",
            post(cancel::<S>),
        )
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
            .detail(format!("Send no `{field}` when `state` is `done`."))
            .build()
    })
    .collect();
    if !errors.is_empty() {
        return Err(validation_failed(errors).into());
    }
    let result = request.result.map(TaskResult::try_from).transpose()?;
    Ok(TaskFinishInput::builder()
        .result(result)
        .ending(TaskEnding::Done)
        .build())
}

fn parse_failure_input(request: FinishTaskRequest) -> Result<TaskFinishInput, ApiProblem> {
    let reason = request
        .reason
        .ok_or_else(|| ApiProblem::invalid("reason", "required", "Send a reason."))?;
    let reason = TaskReason::try_from(reason).map_err(|error| text_problem("reason", error))?;
    let tried = parse_optional_note("tried", request.tried)?;
    let needs = parse_optional_note("needs", request.needs)?;
    let next = parse_optional_note("next", request.next)?;
    let result = request.result.map(TaskResult::try_from).transpose()?;
    let failure = TaskFailureInput::builder()
        .reason(reason)
        .tried(tried)
        .needs(needs)
        .next(next)
        .build();
    Ok(TaskFinishInput::builder()
        .result(result)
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
        None => return Err(ApiProblem::invalid("reason", "required", "Send a reason.")),
        Some(CancelReasonInput::Agent(reason)) => parse_agent_cancel_reason(reason)?,
        Some(CancelReasonInput::Person(_) | CancelReasonInput::Other(_)) => {
            return Err(ApiProblem::invalid(
                "reason",
                "invalid",
                "Send an agent cancel reason with code and words.",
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
        None => return Err(ApiProblem::invalid("reason", "required", "Send a reason.")),
        Some(CancelReasonInput::Person(words)) => {
            TaskReason::try_from(words.clone()).map_err(|error| text_problem("reason", error))?
        }
        Some(CancelReasonInput::Agent(_) | CancelReasonInput::Other(_)) => {
            return Err(ApiProblem::invalid(
                "reason",
                "invalid",
                "Send cancel words as a string.",
            ));
        }
    };
    if request.side_effects.is_some() {
        return Err(ApiProblem::invalid(
            "side_effects",
            "invalid",
            "People cannot send side_effects when canceling a task.",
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
            "Send a cancel code.",
        )),
        Some(Value::String(code)) => TaskCancelCode::try_from(code.as_str()).map_err(Into::into),
        Some(_) => Err(ApiProblem::invalid(
            "reason.code",
            "invalid",
            "Choose duplicate, not_needed, stopped or wont_do.",
        )),
    }
}

fn parse_cancel_words(value: Option<&Value>) -> Result<TaskReason, ApiProblem> {
    match value {
        None => Err(ApiProblem::invalid(
            "reason.words",
            "required",
            "Send cancel words.",
        )),
        Some(Value::String(words)) => {
            TaskReason::try_from(words.clone()).map_err(|error| text_problem("reason.words", error))
        }
        Some(_) => Err(ApiProblem::invalid(
            "reason.words",
            "invalid",
            "Send cancel words as a string.",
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
                "Send reason.of only when code is duplicate.",
            )),
        };
    }
    match value {
        Some(Value::String(of)) if !of.trim().is_empty() => Ok(Some(of.clone())),
        None | Some(Value::String(_)) => Err(ApiProblem::invalid(
            "reason.of",
            "required",
            "Name another task in this space.",
        )),
        Some(_) => Err(ApiProblem::invalid(
            "reason.of",
            "invalid",
            "Name another task in this space.",
        )),
    }
}

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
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
pub(crate) struct TaskWriteResponse {
    outcome: WriteOutcome,
    #[serde(flatten)]
    read: TaskResponse,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

impl TryFrom<TaskWrite> for TaskWriteResponse {
    type Error = ApiProblem;
    fn try_from(written: TaskWrite) -> Result<Self, Self::Error> {
        Ok(Self {
            outcome: WriteOutcome::Done,
            read: written.read.try_into()?,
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

#[derive(Clone, Debug, Serialize)]
struct ClaimRenewDigest {
    renew: bool,
}

async fn prepare_claim_caller<S: WebApiState>(
    state: &S,
    caller: Caller,
    request: &ClaimTaskRequest,
) -> Result<Caller, ApiProblem> {
    if !request.renew {
        check_departure_notice(state, &caller).await?;
    }
    caller.agent()?;
    if !request.renew && request.session_id.is_some() {
        return Err(ApiProblem::invalid(
            "session_id",
            "invalid",
            "Send session_id only with renew.",
        ));
    }
    let Some(session_id) = request.session_id.as_deref() else {
        return Ok(caller);
    };
    state
        .caller_resolver()
        .select_agent(&caller, None, Some(session_id))
        .await
        .map_err(|error| match error.downcast::<TenantError>() {
            Ok(error) => ApiProblem::from(error),
            Err(error) => match error.downcast::<CallerError>() {
                Ok(error) => ApiProblem::from(error),
                Err(error) => ApiProblem::internal(error.as_ref()),
            },
        })
}
