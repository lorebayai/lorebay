use axum::Json;
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use lorebay_core::{
    AgentFileError, CallTarget, FileAt, RemoveFileOutcome, WriteCall, WriteOperation, Written,
    remove_file, resolve_path_target, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;

pub(super) const REMOVE_FILE_ROUTE: &str = "/namespaces/{namespace}/spaces/{space}/files/{file}";

#[derive(Clone, Debug, Default, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RemoveFileRequest {
    #[serde(default)]
    confirm: bool,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RemoveFileResponse {
    outcome: WriteOutcome,
    namespace_id: String,
    space_id: String,
    file_id: String,
    key: String,
    name: String,
    goal_id: String,
    check_id: String,
    #[schema(required = true)]
    finding_id: Option<String>,
    tombstone: String,
    tombstone_code: String,
    tombstone_values: Map<String, Value>,
}

impl From<RemoveFileOutcome> for RemoveFileResponse {
    fn from(value: RemoveFileOutcome) -> Self {
        Self {
            outcome: WriteOutcome::Done,
            namespace_id: value.namespace_id.to_string(),
            space_id: value.space_id.to_string(),
            file_id: value.file_id.to_string(),
            key: value.key,
            name: value.name,
            goal_id: value.goal_id.to_string(),
            check_id: value.check_id.to_string(),
            finding_id: value.finding_id.map(|id| id.to_string()),
            tombstone: value.tombstone,
            tombstone_code: value.tombstone_code,
            tombstone_values: value.tombstone_values,
        }
    }
}

#[utoipa::path(
    delete,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}",
    operation_id = "remove_file",
    description = "Removes a file attached to a check. The attacher or a space lead may remove it. Without confirm, answers 422 with a preview of the file and its finding.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7, if supplied"),
    ),
    request_body(content = Option<RemoveFileRequest>, content_type = "application/json"),
    responses(
        (status = 200, description = "The file was removed and its tombstone stands in its place.", body = RemoveFileResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "space.archived; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed (including missing confirm preview); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(super) async fn remove<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    key: Option<IdempotencyKey>,
    body: Bytes,
) -> Result<(StatusCode, Json<RemoveFileResponse>), ApiProblem> {
    let request = parse_remove_request(&body)?;
    let (space, file, ids) = resolve_remove_target(&state, &caller, &path, key.is_some()).await?;
    let keyed = keyed_write(
        &caller,
        key,
        ("DELETE", REMOVE_FILE_ROUTE, ids),
        Some(&request),
    )?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RemoveFile,
        target: CallTarget::Object(lorebay_core::TargetKind::File, &file),
    };
    if keyed.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let response = match run_remove(&state, &caller, (&space, &file), call, request.confirm).await?
    {
        Written::First(removed) => removed,
        Written::Repeated(_) => repeat_remove_read(&state, &caller, (&space, &file)).await?,
    };
    Ok((StatusCode::OK, Json(RemoveFileResponse::from(response))))
}

fn parse_remove_request(body: &Bytes) -> Result<RemoveFileRequest, ApiProblem> {
    if body.is_empty() {
        Ok(RemoveFileRequest::default())
    } else {
        serde_json::from_slice(body).map_err(|_| lorebay_http::malformed().into())
    }
}

async fn resolve_remove_target<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    path: &FilePath,
    keyed: bool,
) -> Result<(String, String, Vec<Uuid>), ApiProblem> {
    if !keyed {
        return Ok((path.space.clone(), path.file.clone(), Vec::new()));
    }
    let at = FileAt {
        space: &path.space,
        file: &path.file,
    };
    let (space, file) = resolve_path_target(state.library(), caller, at).await?;
    let ids = vec![
        Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
        Uuid::parse_str(&file).map_err(anyhow::Error::from)?,
    ];
    Ok((space, file, ids))
}

async fn run_remove<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    (space, file): (&str, &str),
    call: WriteCall<'_>,
    confirm: bool,
) -> Result<Written<RemoveFileOutcome>, ApiProblem> {
    write_once(state.library(), call, async |write| {
        let removed = remove_file(write, caller, FileAt { space, file }, confirm).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: vec![removed.file_id],
            erasure_entry_id: removed.erasure_entry_id,
        };
        Ok::<_, ApiProblem>((removed, outcome))
    })
    .await
}

async fn repeat_remove_read<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    (space, file): (&str, &str),
) -> Result<RemoveFileOutcome, ApiProblem> {
    // Re-run confirm=true to read the current tombstone and verify authorization.
    let call = WriteCall {
        caller,
        keyed: None,
        operation: WriteOperation::RemoveFile,
        target: CallTarget::Object(lorebay_core::TargetKind::File, file),
    };
    let repeat = write_once(state.library(), call, async |write| {
        let removed = remove_file(write, caller, FileAt { space, file }, true).await?;
        let outcome = RecordedOutcome {
            status: 200_u16,
            result_ids: Vec::new(),
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((removed, outcome))
    })
    .await?;
    match repeat {
        Written::First(removed) => Ok(removed),
        Written::Repeated(_) => Err(AgentFileError::NotFound.into()),
    }
}
