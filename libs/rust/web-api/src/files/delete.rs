use axum::{
    Json,
    extract::State,
    response::{IntoResponse, Response},
};
use lorebay_core::{
    CallTarget, FileAt, FileVersionDeletion, WriteCall, WriteOperation, delete_file_version,
    read_space_file, resolve_path_target, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::records::FileDetailResponse;
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::person_requests::WaitingApprovalResponse;
use crate::person_requests_actions::ask_for_change;
use crate::problems::ApiProblem;

const ROUTE: &str = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}";

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct VersionPath {
    space: String,
    file: String,
    version: i64,
}

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct DeleteVersionRequest {
    #[serde(default)]
    reason: String,
    #[serde(default)]
    confirm: Option<bool>,
    #[serde(default)]
    #[builder(default = None)]
    confirmation: Option<String>,
}

#[utoipa::path(delete, path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}", operation_id = "delete_file_version",
    params(("namespace" = String, Path), ("space" = String, Path), ("file" = String, Path), ("version" = i64, Path)),
    request_body = DeleteVersionRequest,
    responses((status = 200, body = WriteResult<FileDetailResponse>), (status = 202, body = WaitingApprovalResponse),
        (status = 422, description = "validation.failed; confirmation preview", body = ProblemDocument),
        (status = 403, description = "access.role_not_allowed", body = ProblemDocument),
        (status = 404, description = "not_found.generic", body = ProblemDocument),
        (status = 409, description = "file.version_deleted; request.preview_changed; space.archived", body = ProblemDocument),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument)))]
pub(crate) async fn delete<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<VersionPath>,
    key: Option<IdempotencyKey>,
    ApiJson(body): ApiJson<DeleteVersionRequest>,
) -> Result<Response, ApiProblem> {
    let (space, file) = resolve_path_target(
        state.library(),
        &caller,
        FileAt {
            space: &path.space,
            file: &path.file,
        },
    )
    .await?;
    if caller.is_agent() {
        let mut arguments = json!({"file": file, "version": path.version, "reason": body.reason});
        if let Some(confirm) = body.confirm {
            arguments["confirm"] = json!(confirm);
        }
        return ask_for_change(
            state.library(),
            &caller,
            ("DELETE", Some(&space), key, ROUTE),
            Vec::new(),
            ("delete_file", arguments),
        )
        .await
        .map_err(ApiProblem::from);
    }
    let path = VersionPath {
        space,
        file,
        version: path.version,
    };
    delete_as_person(&state, &caller, path, (key, body)).await
}

async fn delete_as_person<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    path: VersionPath,
    (key, body): (Option<IdempotencyKey>, DeleteVersionRequest),
) -> Result<Response, ApiProblem> {
    let at = FileAt {
        space: &path.space,
        file: &path.file,
    };
    let keyed = delete_keyed_write(caller, key, &path, &body)?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::DeleteFile,
        target: CallTarget::Space(&path.space),
    };
    let confirm = body.confirm.unwrap_or_default() && body.confirmation.is_some();
    write_once(state.library(), call, async |write| {
        delete_file_version(
            write,
            caller,
            at.clone(),
            FileVersionDeletion {
                version: path.version,
                reason: body.reason.clone(),
                confirm,
                confirmation: body.confirmation.clone(),
            },
        )
        .await?;
        Ok::<_, ApiProblem>((
            (),
            RecordedOutcome {
                status: 200,
                result_ids: Vec::new(),
                erasure_entry_id: None,
            },
        ))
    })
    .await?;
    let detail = read_space_file(state.library(), state.file_streams(), caller, at, None).await?;
    let mut response = FileDetailResponse::try_from(detail)?;
    if let FileDetailResponse::Erased(erased) = &mut response {
        erased.id = Some(path.file);
    }
    Ok(Json(WriteResult::done(response)).into_response())
}

fn delete_keyed_write(
    caller: &lorebay_core::Caller,
    key: Option<IdempotencyKey>,
    path: &VersionPath,
    body: &DeleteVersionRequest,
) -> Result<Option<lorebay_http::KeyedWrite>, ApiProblem> {
    let document = json!({
        "version": path.version,
        "reason": body.reason,
        "confirm": body.confirm,
        "confirmation": body.confirmation,
    });
    keyed_write(
        caller,
        key,
        (
            "DELETE",
            ROUTE,
            vec![
                Uuid::parse_str(&path.space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&path.file).map_err(anyhow::Error::from)?,
            ],
        ),
        Some(&document),
    )
}
