use axum::extract::{FromRequestParts, Query, State};
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::routing::{get, post};
use axum::{Json, Router};
use lorebay_core::{
    AgentFile, AgentFileRole, CancelTaskInput, Checkpoint, CheckpointAdded, CheckpointSteps,
    CreatedTask, LatestCheckpoint, NamespaceTaskSummary, NewCheckpoint, PageOptions, ParentTask,
    SpaceIdentity, TaskChanges, TaskClaim, TaskFilters, TaskFlag, TaskGroup, TaskGroupPage,
    TaskGroupQuery, TaskGroups, TaskInclude, TaskKeyword, TaskRead, TaskResult, TaskResultVersion,
    TaskState, TaskSummary, TaskTarget, TaskTextError, TaskTitle, TaskWrite, add_checkpoint,
    cancel_task, change_task, claim_task, create_task, decode_task_id, encode_task_id,
    list_namespace_tasks, list_task_groups, plan_task, read_checkpoint, read_outline, read_task,
    read_task_by_id,
};
use lorebay_core::{CallTarget, WriteCall, WriteOperation, Written, write_once};
use lorebay_http::WriteOutcome;
use lorebay_http::WriteResult;
use lorebay_http::{ApiTime, Page, PageQuery, malformed};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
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
        deserialize_with = "present_string",
        skip_serializing_if = "Option::is_none"
    )]
    #[schema(nullable = false)]
    parent: Option<String>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddCheckpointRequest {
    #[serde(default, deserialize_with = "present_string")]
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
pub(crate) struct ChangeTaskRequest {
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    title: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    result: Option<String>,
    result_version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct FinishTaskRequest {
    state: String,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    reason: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(nullable = false)]
    result: Option<String>,
    result_version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CancelTaskRequest {
    #[serde(default)]
    confirm: bool,
    #[serde(default, deserialize_with = "present_string")]
    #[schema(required = true, nullable = false)]
    reason: Option<String>,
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
    result: String,
    result_version: i64,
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
    result: String,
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

impl TryFrom<ChangeTaskRequest> for TaskChanges {
    type Error = ApiProblem;

    fn try_from(request: ChangeTaskRequest) -> Result<Self, Self::Error> {
        check_result_version(request.result_version)?;
        let title = request
            .title
            .map(TaskTitle::try_from)
            .transpose()
            .map_err(|error| text_problem("title", error))?;
        let changes = Self::builder()
            .title(title)
            .state(None::<TaskState>)
            .result(task_result(request.result)?)
            .result_version(request.result_version)
            .build();
        changes.validate()?;
        Ok(changes)
    }
}

impl TryFrom<FinishTaskRequest> for TaskChanges {
    type Error = ApiProblem;

    fn try_from(request: FinishTaskRequest) -> Result<Self, Self::Error> {
        check_result_version(request.result_version)?;
        let state = match request.state.as_str() {
            "done" => TaskState::Done,
            "failed" => TaskState::Failed,
            _ => {
                return Err(ApiProblem::invalid(
                    "state",
                    "invalid",
                    "Send `done` or `failed`.",
                ));
            }
        };
        if (state == TaskState::Failed) != request.reason.is_some() {
            return Err(ApiProblem::invalid(
                "reason",
                if request.reason.is_some() {
                    "invalid"
                } else {
                    "required"
                },
                "Send a reason for `failed`, and none for `done`.",
            ));
        }
        let changes = Self::builder()
            .title(None::<TaskTitle>)
            .state(state)
            .state_reason(request.reason)
            .result(task_result(request.result)?)
            .result_version(request.result_version)
            .build();
        changes.validate()?;
        lorebay_core::validate_reason_characters(changes.state_reason.as_deref())?;
        Ok(changes)
    }
}

impl TryFrom<CancelTaskRequest> for CancelTaskInput {
    type Error = ApiProblem;

    fn try_from(request: CancelTaskRequest) -> Result<Self, Self::Error> {
        let reason = request
            .reason
            .ok_or_else(|| ApiProblem::invalid("reason", "required", "Send a reason."))?;
        lorebay_core::validate_reason_characters(Some(&reason))?;
        Ok(Self {
            reason,
            confirm: request.confirm,
        })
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
            .result(task.result.clone())
            .result_version(task.result_version)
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
            .result(version.result)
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
        (status = 409, description = "task.not_holder; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
        (status = 409, description = "task.not_holder; task.result_changed; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
        operation: if changes.state == Some(TaskState::Canceled) {
            WriteOperation::CancelTask
        } else {
            WriteOperation::ChangeTask
        },
        target: CallTarget::Object(lorebay_core::TargetKind::Task, &task_id),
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
    responses(
        (status = 200, body = WriteResult<TaskResponse>),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "task.held; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
) -> Result<Json<WriteResult<TaskResponse>>, ApiProblem> {
    caller.agent()?;
    let (space, task_id, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/claim",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, None::<&()>)?;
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
        let task = claim_task(write, &caller, target).await?;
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
        (status = 409, description = "task.not_holder; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
        (status = 409, description = "task.not_holder; task.result_changed; task.state_invalid", body = ProblemDocument, content_type = "application/problem+json"),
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
    let changes = request.clone().try_into()?;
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
        operation: WriteOperation::ChangeTask,
        target: CallTarget::Object(lorebay_core::TargetKind::Task, &task_id),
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
    let changes = request.clone().try_into()?;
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
        target: CallTarget::Object(lorebay_core::TargetKind::Task, &task_id),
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

fn check_result_version(version: Option<i64>) -> Result<(), ApiProblem> {
    if version.is_some_and(|version| version <= 0) {
        return Err(ApiProblem::invalid(
            "result_version",
            "invalid",
            "`result_version` must be a positive integer or null.",
        ));
    }
    Ok(())
}

fn task_result(result: Option<String>) -> Result<Option<TaskResult>, ApiProblem> {
    result
        .map(TaskResult::try_from)
        .transpose()
        .map_err(|error| text_problem("result", error))
}

fn present_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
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
