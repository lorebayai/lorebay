use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use lorebay_core::{
    AgentFile, AgentFileRole, Checkpoint, CheckpointAdded, CheckpointContent, CreatedTask,
    TaskChanges, TaskFilters, TaskInclude, TaskKeyword, TaskRead, TaskResult, TaskResultVersion,
    TaskState, TaskSummary, TaskTarget, TaskTitle, add_checkpoint, change_task, claim_task,
    create_task, list_tasks, plan_task, read_outline, read_task,
};
use lorebay_http::{ApiTime, Page, PageQuery};
use lorebay_types::Secret;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::pagination::{api_page, page_options};
use crate::problems::{ApiProblem, text_problem};
use crate::spaces::SpacePath;
use crate::times::{api_time, optional_time};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CreateTaskRequest {
    title: String,
    #[serde(default)]
    planned: bool,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct AddCheckpointRequest {
    content: String,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ChangeTaskRequest {
    #[serde(default, deserialize_with = "present_string")]
    title: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    result: Option<String>,
    result_version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct FinishTaskRequest {
    state: String,
    #[serde(default, deserialize_with = "present_string")]
    reason: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    result: Option<String>,
    result_version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct CancelTaskRequest {
    #[serde(default, deserialize_with = "present_string")]
    reason: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskPath {
    pub(crate) space: String,
    pub(crate) task: Secret<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ListTasksQuery {
    person: Option<String>,
    agent: Option<String>,
    state: Option<String>,
    #[serde(default)]
    own_open: bool,
    #[serde(default)]
    claimable: bool,
    keyword: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct ReadTaskQuery {
    #[serde(default)]
    include_outline: bool,
    #[serde(default)]
    include_results: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreatedTaskResponse {
    key: String,
    task_id: Secret<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskSummaryResponse {
    key: String,
    task_id: Secret<String>,
    title: String,
    state: TaskState,
    person: String,
    agent_name: Option<String>,
    holder: Option<String>,
    state_reason: Option<String>,
    planner: Option<String>,
    planner_agent_name: Option<String>,
    last_activity_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResponse {
    #[serde(flatten)]
    summary: TaskSummaryResponse,
    state_changed_by: String,
    state_changed_agent_name: Option<String>,
    state_changed_at: ApiTime,
    result: String,
    result_version: i64,
    created_at: ApiTime,
    started_at: Option<ApiTime>,
    ended_at: Option<ApiTime>,
    files: Vec<AgentFileResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    outline: Option<Page<CheckpointResponse>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    results: Option<Page<TaskResultVersionResponse>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointResponse {
    time: ApiTime,
    agent_name: String,
    content: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CheckpointAddedResponse {
    time: ApiTime,
    task_title: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResultVersionResponse {
    version: i64,
    result: String,
    person: String,
    agent_name: String,
    created_at: ApiTime,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AgentFileResponse {
    id: String,
    key: String,
    agent_name: String,
    file_name: String,
    summary: String,
    role: AgentFileRole,
    text: Option<String>,
    size: i64,
    created_at: ApiTime,
    completed_at: ApiTime,
}

impl TryFrom<CreateTaskRequest> for TaskTitle {
    type Error = ApiProblem;

    fn try_from(request: CreateTaskRequest) -> Result<Self, Self::Error> {
        Self::try_from(request.title).map_err(|error| text_problem("title", error))
    }
}

impl TryFrom<AddCheckpointRequest> for CheckpointContent {
    type Error = ApiProblem;

    fn try_from(request: AddCheckpointRequest) -> Result<Self, Self::Error> {
        Self::try_from(request.content).map_err(|error| text_problem("content", error))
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
        Ok(changes)
    }
}

impl TryFrom<CancelTaskRequest> for TaskChanges {
    type Error = ApiProblem;

    fn try_from(request: CancelTaskRequest) -> Result<Self, Self::Error> {
        let reason = request
            .reason
            .ok_or_else(|| ApiProblem::invalid("reason", "required", "Send a reason."))?;
        let changes = Self::builder()
            .title(None::<TaskTitle>)
            .state(TaskState::Canceled)
            .state_reason(reason)
            .result(None::<TaskResult>)
            .build();
        changes.validate()?;
        Ok(changes)
    }
}

impl TryFrom<ListTasksQuery> for TaskFilters {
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
        let filters = Self::builder()
            .person(query.person)
            .agent(query.agent)
            .state(state)
            .own_open(query.own_open)
            .claimable(query.claimable)
            .keyword(keyword)
            .build();
        filters.validate()?;
        Ok(filters)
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

impl From<CreatedTask> for CreatedTaskResponse {
    fn from(task: CreatedTask) -> Self {
        Self::builder().key(task.key).task_id(task.task_id).build()
    }
}

impl TryFrom<TaskSummary> for TaskSummaryResponse {
    type Error = ApiProblem;

    fn try_from(task: TaskSummary) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .key(task.key)
            .task_id(task.task_id)
            .title(task.title)
            .state(task.state)
            .person(task.person)
            .agent_name(task.agent_name)
            .holder(task.holder)
            .state_reason(task.state_reason)
            .planner(task.planner)
            .planner_agent_name(task.planner_agent_name)
            .last_activity_at(api_time(task.last_activity_at)?)
            .build())
    }
}

impl TryFrom<TaskRead> for TaskResponse {
    type Error = ApiProblem;

    fn try_from(read: TaskRead) -> Result<Self, Self::Error> {
        let task = read.task;
        Ok(Self::builder()
            .state_changed_by(task.state_changed_by.clone())
            .state_changed_agent_name(task.state_changed_agent_name.clone())
            .state_changed_at(api_time(task.state_changed_at)?)
            .result(task.result.clone())
            .result_version(task.result_version)
            .created_at(api_time(task.created_at)?)
            .started_at(optional_time(task.started_at)?)
            .ended_at(optional_time(task.ended_at)?)
            .summary(TaskSummaryResponse::try_from(TaskSummary::from(task))?)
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
            .time(api_time(checkpoint.time)?)
            .agent_name(checkpoint.agent_name)
            .content(checkpoint.content)
            .build())
    }
}

impl TryFrom<CheckpointAdded> for CheckpointAddedResponse {
    type Error = ApiProblem;

    fn try_from(checkpoint: CheckpointAdded) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .time(api_time(checkpoint.time)?)
            .task_title(checkpoint.task_title)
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
            .agent_name(file.agent_name)
            .file_name(file.file_name)
            .summary(file.summary)
            .role(file.role)
            .text(file.text)
            .size(file.size)
            .created_at(api_time(file.created_at)?)
            .completed_at(api_time(file.completed_at)?)
            .build())
    }
}

pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    page: PageQuery,
    ApiQuery(query): ApiQuery<ListTasksQuery>,
) -> Result<Json<Page<TaskSummaryResponse>>, ApiProblem> {
    let filters = query.try_into()?;
    let page = list_tasks(
        state.library(),
        &caller,
        &path.space,
        page_options(&page),
        filters,
    )
    .await?;
    Ok(Json(api_page(page)?))
}

pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<SpacePath>,
    ApiJson(request): ApiJson<CreateTaskRequest>,
) -> Result<(StatusCode, Json<CreatedTaskResponse>), ApiProblem> {
    let planned = request.planned;
    let title = request.try_into()?;
    let task = state
        .library()
        .run_write(async |write| {
            if planned {
                plan_task(write, &caller, &path.space, title).await
            } else {
                create_task(write, &caller, &path.space, title).await
            }
        })
        .await?;
    Ok((StatusCode::CREATED, Json(task.into())))
}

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

pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(request): ApiJson<ChangeTaskRequest>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let changes = request.try_into()?;
    let target = TaskTarget {
        path_space: Some(&path.space),
        task_id: path.task.expose(),
    };
    let task = state
        .library()
        .run_write(async |write| change_task(write, &caller, target, changes).await)
        .await?;
    Ok(Json(task.try_into()?))
}

pub(crate) async fn claim<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let target = TaskTarget {
        path_space: Some(&path.space),
        task_id: path.task.expose(),
    };
    let task = state
        .library()
        .run_write(async |write| claim_task(write, &caller, target).await)
        .await?;
    Ok(Json(task.try_into()?))
}

pub(crate) async fn append_checkpoint<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(request): ApiJson<AddCheckpointRequest>,
) -> Result<(StatusCode, Json<CheckpointAddedResponse>), ApiProblem> {
    let content = request.try_into()?;
    let target = TaskTarget {
        path_space: Some(&path.space),
        task_id: path.task.expose(),
    };
    let checkpoint = state
        .library()
        .run_write(async |write| add_checkpoint(write, &caller, target, content).await)
        .await?;
    Ok((StatusCode::CREATED, Json(checkpoint.try_into()?)))
}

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

pub(crate) async fn finish<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(request): ApiJson<FinishTaskRequest>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let changes = request.try_into()?;
    let target = TaskTarget {
        path_space: Some(&path.space),
        task_id: path.task.expose(),
    };
    let task = state
        .library()
        .run_write(async |write| change_task(write, &caller, target, changes).await)
        .await?;
    Ok(Json(task.try_into()?))
}

pub(crate) async fn cancel<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    ApiJson(request): ApiJson<CancelTaskRequest>,
) -> Result<Json<TaskResponse>, ApiProblem> {
    let changes = request.try_into()?;
    let target = TaskTarget {
        path_space: Some(&path.space),
        task_id: path.task.expose(),
    };
    let task = state
        .library()
        .run_write(async |write| change_task(write, &caller, target, changes).await)
        .await?;
    Ok(Json(task.try_into()?))
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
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
