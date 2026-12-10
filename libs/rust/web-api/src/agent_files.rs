use axum::Router;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::routing::delete as delete_route;
use lorebay_core::{TaskTarget, delete_agent_file};
use lorebay_http::Envelope;
use lorebay_problem::FieldError;
use lorebay_types::Secret;

use crate::{ApiCaller, WebApiError, WebApiState};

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
    Router::new().route(
        "/spaces/{space}/tasks/{task}/files/{key}",
        delete_route(delete::<S>),
    )
}
