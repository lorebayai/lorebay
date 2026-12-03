use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{delete as delete_route, get, post};
use axum::{Json, Router};
use lorebay_core::{
    AgentFile, Checkpoint, CheckpointAdded, CheckpointContent, CreatedTask, Page, PageOptions,
    TaskChanges, TaskError, TaskFilters, TaskInclude, TaskKeyword, TaskRead, TaskResult,
    TaskResultVersion, TaskState, TaskStateError, TaskSummary, TaskTarget, TaskTextError,
    TaskTitle, add_checkpoint, change_task, create_task, delete_checkpoint, delete_task,
    list_tasks, plan_task, read_scratchpad, read_task, read_task_results,
};
use lorebay_http::{Envelope, ListQuery, Meta};
use lorebay_problem::FieldError;
use lorebay_types::Secret;
use serde::{Deserialize, Deserializer, Serialize};
use typed_builder::TypedBuilder;

use crate::{ApiCaller, WebApiError, WebApiState, invalid_json, invalid_query, list_options};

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
    state: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    state_reason: Option<String>,
    #[serde(default, deserialize_with = "present_string")]
    result: Option<String>,
    result_version: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct ListTasksQuery {
    page_size: Option<String>,
    cursor: Option<String>,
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
#[serde(deny_unknown_fields)]
pub(crate) struct ReadTaskQuery {
    #[serde(default)]
    include_scratchpad: bool,
    #[serde(default)]
    include_results: bool,
    page_size: Option<String>,
    cursor: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreatedTaskResponse {
    key: String,
    task_id: Secret<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TaskResponse {
    #[serde(flatten)]
    summary: TaskSummary,
    state_changed_by: String,
    state_changed_agent_name: Option<String>,
    state_changed_at: i64,
    result: String,
    result_version: i64,
    created_at: i64,
    started_at: Option<i64>,
    ended_at: Option<i64>,
    files: Vec<AgentFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scratchpad: Option<Envelope<Vec<Checkpoint>>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    results: Option<Envelope<Vec<TaskResultVersion>>>,
}

impl TryFrom<CreateTaskRequest> for TaskTitle {
    type Error = WebApiError;

    fn try_from(request: CreateTaskRequest) -> Result<Self, Self::Error> {
        Self::try_from(request.title).map_err(|error| invalid_text("title", error))
    }
}

impl TryFrom<AddCheckpointRequest> for CheckpointContent {
    type Error = WebApiError;

    fn try_from(request: AddCheckpointRequest) -> Result<Self, Self::Error> {
        Self::try_from(request.content).map_err(|error| invalid_text("content", error))
    }
}

impl TryFrom<ChangeTaskRequest> for TaskChanges {
    type Error = WebApiError;

    fn try_from(request: ChangeTaskRequest) -> Result<Self, Self::Error> {
        if request.result_version.is_some_and(|version| version <= 0) {
            return Err(invalid_field(
                "result_version",
                "invalid",
                "`result_version` must be a positive integer or null.",
            ));
        }
        let title = request
            .title
            .map(TaskTitle::try_from)
            .transpose()
            .map_err(|error| invalid_text("title", error))?;
        let state = request
            .state
            .as_deref()
            .map(TaskState::try_from)
            .transpose()
            .map_err(|error| {
                invalid_field(
                    TaskStateError::FIELD,
                    TaskStateError::FIELD_CODE,
                    &error.to_string(),
                )
            })?;
        let result = request
            .result
            .map(TaskResult::try_from)
            .transpose()
            .map_err(|error| invalid_text("result", error))?;
        let changes = Self::builder()
            .title(title)
            .state(state)
            .state_reason(request.state_reason)
            .result(result)
            .result_version(request.result_version)
            .build();
        changes.validate()?;
        Ok(changes)
    }
}

impl TryFrom<ListTasksQuery> for (PageOptions, TaskFilters) {
    type Error = WebApiError;

    fn try_from(query: ListTasksQuery) -> Result<Self, Self::Error> {
        let state = query
            .state
            .as_deref()
            .map(TaskState::try_from)
            .transpose()
            .map_err(invalid_filter)?;
        let keyword = query
            .keyword
            .map(TaskKeyword::try_from)
            .transpose()
            .map_err(|error| WebApiError::InvalidQuery(vec![text_error("keyword", error)]))?;
        let filters = TaskFilters::builder()
            .person(query.person)
            .agent(query.agent)
            .state(state)
            .own_open(query.own_open)
            .claimable(query.claimable)
            .keyword(keyword)
            .build();
        filters.validate().map_err(TaskError::from)?;
        let page = list_options(
            ListQuery::builder()
                .page_size(query.page_size)
                .cursor(query.cursor)
                .build(),
        )?;
        Ok((page, filters))
    }
}

impl ReadTaskQuery {
    pub(crate) fn include(self) -> Result<Option<TaskInclude>, WebApiError> {
        if self.include_scratchpad && self.include_results {
            return Err(invalid_query("query"));
        }
        if !self.include_scratchpad && !self.include_results {
            if self.page_size.is_some() {
                return Err(invalid_query("page_size"));
            }
            if self.cursor.is_some() {
                return Err(invalid_query("cursor"));
            }
            return Ok(None);
        }
        let options = ListQuery::builder()
            .page_size(self.page_size)
            .cursor(self.cursor)
            .build();
        let options = list_options(options)?;
        Ok(Some(if self.include_results {
            TaskInclude::Results(options)
        } else {
            TaskInclude::Scratchpad(options)
        }))
    }
}

impl From<CreatedTask> for CreatedTaskResponse {
    fn from(task: CreatedTask) -> Self {
        Self::builder().key(task.key).task_id(task.task_id).build()
    }
}

impl From<TaskRead> for TaskResponse {
    fn from(read: TaskRead) -> Self {
        Self::builder()
            .state_changed_by(read.task.state_changed_by.clone())
            .state_changed_agent_name(read.task.state_changed_agent_name.clone())
            .state_changed_at(read.task.state_changed_at)
            .result(read.task.result.clone())
            .result_version(read.task.result_version)
            .created_at(read.task.created_at)
            .started_at(read.task.started_at)
            .ended_at(read.task.ended_at)
            .summary(TaskSummary::from(read.task))
            .files(read.files)
            .scratchpad(read.scratchpad.map(checkpoint_page))
            .results(read.results.map(result_page))
            .build()
    }
}

pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<String>, PathRejection>,
    request: Result<Json<CreateTaskRequest>, JsonRejection>,
) -> Result<(StatusCode, Envelope<CreatedTaskResponse>), WebApiError> {
    let Path(space) = path.map_err(invalid_path)?;
    let Json(request) = request.map_err(invalid_json)?;
    let planned = request.planned;
    let title = request.try_into()?;
    let task = state
        .library()
        .run_write(async |write| {
            if planned {
                plan_task(write, &caller, &space, title).await
            } else {
                create_task(write, &caller, &space, title).await
            }
        })
        .await?;
    Ok((StatusCode::CREATED, Envelope::builder().data(task).build()))
}

pub(crate) async fn append_checkpoint<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, Secret<String>)>, PathRejection>,
    request: Result<Json<AddCheckpointRequest>, JsonRejection>,
) -> Result<(StatusCode, Envelope<CheckpointAdded>), WebApiError> {
    let Path((space, task_id)) = path.map_err(invalid_path)?;
    let Json(request) = request.map_err(invalid_json)?;
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: task_id.expose(),
    };
    let input = request.try_into()?;
    let checkpoint = state
        .library()
        .run_write(async |write| add_checkpoint(write, &caller, target, input).await)
        .await?;
    Ok((
        StatusCode::CREATED,
        Envelope::builder().data(checkpoint).build(),
    ))
}

pub(crate) async fn change<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, Secret<String>)>, PathRejection>,
    request: Result<Json<ChangeTaskRequest>, JsonRejection>,
) -> Result<Envelope<TaskResponse>, WebApiError> {
    let Path((space, task_id)) = path.map_err(invalid_path)?;
    let Json(request) = request.map_err(invalid_json)?;
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: task_id.expose(),
    };
    let input = request.try_into()?;
    let task = state
        .library()
        .run_write(async |write| change_task(write, &caller, target, input).await)
        .await?;
    Ok(Envelope::builder().data(task).build())
}

pub(crate) async fn delete<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, Secret<String>)>, PathRejection>,
) -> Result<Envelope<()>, WebApiError> {
    let Path((space, task_id)) = path.map_err(invalid_path)?;
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: task_id.expose(),
    };
    state
        .library()
        .run_write(async |write| delete_task(write, &caller, target).await)
        .await?;
    Ok(Envelope::builder().data(()).build())
}

pub(crate) async fn remove_checkpoint<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, Secret<String>, String)>, PathRejection>,
) -> Result<Envelope<()>, WebApiError> {
    let Path((space, task_id, time)) = path.map_err(invalid_path)?;
    let time = time.parse::<i64>().map_err(|_| {
        WebApiError::InvalidPath(vec![
            FieldError::builder()
                .field("time")
                .code("invalid")
                .message("Expected an integer checkpoint time.")
                .build(),
        ])
    })?;
    let target = TaskTarget {
        path_space: Some(&space),
        task_id: task_id.expose(),
    };
    state
        .library()
        .run_write(async |write| delete_checkpoint(write, &caller, target, time).await)
        .await?;
    Ok(Envelope::builder().data(()).build())
}

pub(crate) async fn list<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<String>, PathRejection>,
    query: Result<Query<ListTasksQuery>, QueryRejection>,
) -> Result<Envelope<Vec<TaskSummary>>, WebApiError> {
    let Path(space) = path.map_err(invalid_path)?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let (options, filters) = query.try_into()?;
    let page = list_tasks(state.library(), &caller, &space, options, filters).await?;
    Ok(Envelope::builder()
        .data(page.items)
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build())
}

pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<ReadTaskQuery>, QueryRejection>,
) -> Result<Envelope<TaskResponse>, WebApiError> {
    let Path((space, key)) = path.map_err(invalid_path)?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let task = read_task(state.library(), &caller, &space, &key, query.include()?).await?;
    Ok(Envelope::builder().data(task).build())
}

pub(crate) async fn scratchpad<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Envelope<Vec<Checkpoint>>, WebApiError> {
    let Path((space, key)) = path.map_err(invalid_path)?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let page =
        read_scratchpad(state.library(), &caller, &space, &key, list_options(query)?).await?;
    Ok(checkpoint_page(page))
}

pub(crate) async fn results<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, String)>, PathRejection>,
    query: Result<Query<ListQuery>, QueryRejection>,
) -> Result<Envelope<Vec<TaskResultVersion>>, WebApiError> {
    let Path((space, key)) = path.map_err(invalid_path)?;
    let Query(query) = query.map_err(|_| invalid_query("query"))?;
    let page =
        read_task_results(state.library(), &caller, &space, &key, list_options(query)?).await?;
    Ok(result_page(page))
}

fn result_page(page: Page<TaskResultVersion>) -> Envelope<Vec<TaskResultVersion>> {
    Envelope::builder()
        .data(page.items)
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build()
}

pub(crate) fn invalid_text(field: &str, error: TaskTextError) -> WebApiError {
    WebApiError::InvalidBody(vec![text_error(field, error)])
}

fn checkpoint_page(page: Page<Checkpoint>) -> Envelope<Vec<Checkpoint>> {
    Envelope::builder()
        .data(page.items)
        .meta(Meta::builder().next_cursor(page.next_cursor).build())
        .build()
}

fn text_error(field: &str, error: TaskTextError) -> FieldError {
    let code = match error {
        TaskTextError::Empty => "required",
        TaskTextError::TooLong(_) => "too_long",
        _ => "invalid",
    };
    FieldError::builder()
        .field(field)
        .code(code)
        .message(error.to_string())
        .build()
}

fn invalid_filter(error: TaskStateError) -> WebApiError {
    WebApiError::InvalidQuery(vec![
        FieldError::builder()
            .field(TaskStateError::FIELD)
            .code(TaskStateError::FIELD_CODE)
            .message(error.to_string())
            .build(),
    ])
}

fn invalid_field(field: &str, code: &str, message: &str) -> WebApiError {
    WebApiError::InvalidBody(vec![
        FieldError::builder()
            .field(field)
            .code(code)
            .message(message)
            .build(),
    ])
}

fn present_string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    String::deserialize(deserializer).map(Some)
}

fn invalid_path(_error: PathRejection) -> WebApiError {
    WebApiError::InvalidPath(vec![
        FieldError::builder()
            .field("path")
            .code("invalid")
            .message("Expected valid UTF-8 space and task identifiers.")
            .build(),
    ])
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/spaces/{space}/tasks", get(list::<S>).post(create::<S>))
        .route(
            "/spaces/{space}/tasks/{task}",
            get(read::<S>).patch(change::<S>).delete(delete::<S>),
        )
        .route(
            "/spaces/{space}/tasks/{task}/checkpoints",
            post(append_checkpoint::<S>),
        )
        .route(
            "/spaces/{space}/tasks/{task}/checkpoints/{time}",
            delete_route(remove_checkpoint::<S>),
        )
        .route(
            "/spaces/{space}/tasks/{task}/scratchpad",
            get(scratchpad::<S>),
        )
        .route("/spaces/{space}/tasks/{task}/results", get(results::<S>))
}
