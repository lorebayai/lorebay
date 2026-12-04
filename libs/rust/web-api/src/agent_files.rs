use axum::extract::rejection::{JsonRejection, PathRejection};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::{delete as delete_route, get, post};
use axum::{Json, Router};
use lorebay_core::{
    AgentFileCompleted, AgentFileName, AgentFileRegistered, AgentFileSummary, AgentFileTextError,
    DownloadRequest, NewAgentFile, TaskTarget, complete_agent_file, delete_agent_file,
    get_agent_file_download_url, prepare_agent_file_completion, register_agent_file,
};
use lorebay_http::Envelope;
use lorebay_problem::FieldError;
use lorebay_types::Secret;
use serde::Deserialize;
use typed_builder::TypedBuilder;

use crate::{ApiCaller, WebApiError, WebApiState, invalid_json};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RegisterAgentFileRequest {
    file_name: String,
    summary: String,
}

impl TryFrom<RegisterAgentFileRequest> for NewAgentFile {
    type Error = WebApiError;

    fn try_from(request: RegisterAgentFileRequest) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .file_name(
                AgentFileName::try_from(request.file_name)
                    .map_err(|error| invalid_text("file_name", error))?,
            )
            .summary(
                AgentFileSummary::try_from(request.summary)
                    .map_err(|error| invalid_text("summary", error))?,
            )
            .build())
    }
}

pub(crate) async fn download_url<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, String)>, PathRejection>,
) -> Result<Envelope<DownloadRequest>, WebApiError> {
    let Path((space, key)) = path.map_err(invalid_path)?;
    let download = get_agent_file_download_url(state.library(), &caller, &space, &key).await?;
    Ok(Envelope::builder().data(download).build())
}

pub(crate) async fn register<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, Secret<String>)>, PathRejection>,
    request: Result<Json<RegisterAgentFileRequest>, JsonRejection>,
) -> Result<(StatusCode, Envelope<AgentFileRegistered>), WebApiError> {
    let Path((space, task_id)) = path.map_err(invalid_path)?;
    let Json(request) = request.map_err(invalid_json)?;
    let target = TaskTarget::builder()
        .path_space(Some(space.as_str()))
        .task_id(task_id.expose().as_str())
        .build();
    let input = request.try_into()?;
    let registration = state
        .library()
        .run_write(async |write| register_agent_file(write, &caller, target, input).await)
        .await?;
    let agent_file = registration.issue_upload(state.library()).await?;
    Ok((
        StatusCode::CREATED,
        Envelope::builder().data(agent_file).build(),
    ))
}

pub(crate) async fn complete<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, Secret<String>, String)>, PathRejection>,
) -> Result<Envelope<AgentFileCompleted>, WebApiError> {
    let Path((space, task_id, key)) = path.map_err(invalid_path)?;
    let target = TaskTarget::builder()
        .path_space(Some(space.as_str()))
        .task_id(task_id.expose().as_str())
        .build();
    let prepared = prepare_agent_file_completion(state.library(), &caller, target, &key).await?;
    let completion = state
        .library()
        .run_write(async |write| complete_agent_file(write, &caller, target, prepared).await)
        .await?;
    let agent_file = completion.into_result()?;
    Ok(Envelope::builder().data(agent_file).build())
}

pub(crate) async fn delete<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    path: Result<Path<(String, Secret<String>, String)>, PathRejection>,
) -> Result<Envelope<()>, WebApiError> {
    let Path((space, task_id, key)) = path.map_err(invalid_path)?;
    let target = TaskTarget::builder()
        .path_space(Some(space.as_str()))
        .task_id(task_id.expose().as_str())
        .build();
    state
        .library()
        .run_write(async |write| delete_agent_file(write, &caller, target, &key).await)
        .await?;
    Ok(Envelope::builder().data(()).build())
}

fn invalid_text(field: &str, error: AgentFileTextError) -> WebApiError {
    let code = match error {
        AgentFileTextError::Empty => "required",
        AgentFileTextError::TooManyBytes(_) | AgentFileTextError::TooManyCharacters(_) => {
            "too_long"
        }
        _ => "invalid",
    };
    WebApiError::InvalidBody(vec![
        FieldError::builder()
            .field(field)
            .code(code)
            .message(error.to_string())
            .build(),
    ])
}

fn invalid_path(_error: PathRejection) -> WebApiError {
    WebApiError::InvalidPath(vec![
        FieldError::builder()
            .field("path")
            .code("invalid")
            .message("Expected valid UTF-8 space, task and file identifiers.")
            .build(),
    ])
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route("/spaces/{space}/files/{key}/url", get(download_url::<S>))
        .route("/spaces/{space}/tasks/{task}/files", post(register::<S>))
        .route(
            "/spaces/{space}/tasks/{task}/files/{key}",
            delete_route(delete::<S>),
        )
        .route(
            "/spaces/{space}/tasks/{task}/files/{key}/complete",
            post(complete::<S>),
        )
}
