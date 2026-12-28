use axum::Json;
use axum::extract::State;
use lorebay_core::{
    AgentFileCompleted, CallTarget, Caller, FileAt, FileRestoreTarget, WriteCall, WriteOperation,
    Written, abandon_file_restore, find_repeat, prepare_file_restore, repeat_file_restore,
    resolve_file_restore, restore_file, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteOutcome};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::upload::FilePath;
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::problems::ApiProblem;

pub(super) const RESTORE_ROUTE: &str =
    "/namespaces/{namespace}/spaces/{space}/files/{file}/restore";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RestoreRequest {
    version: i64,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct RestoreResponse {
    outcome: WriteOutcome,
    id: String,
    key: String,
    short_link: Option<String>,
    namespace_id: String,
    space_id: String,
    version: u64,
    restored_from: String,
    restored_from_version: u64,
}

impl TryFrom<AgentFileCompleted> for RestoreResponse {
    type Error = ApiProblem;

    fn try_from(value: AgentFileCompleted) -> Result<Self, Self::Error> {
        let file = value.agent_file;
        let missing = || anyhow::anyhow!("Incomplete restored version");
        Ok(Self {
            outcome: WriteOutcome::Done,
            id: file.id,
            key: file.key,
            short_link: file.short_link,
            namespace_id: value.namespace_id,
            space_id: value.space_id,
            version: file.version.ok_or_else(missing)?,
            restored_from: file.restored_from.ok_or_else(missing)?,
            restored_from_version: file.restored_from_version.ok_or_else(missing)?,
        })
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/restore",
    operation_id = "restore_file",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, description = "UUIDv7, if supplied"),
    ),
    request_body = RestoreRequest,
    responses(
        (status = 200, description = "The restored version", body = RestoreResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument),
        (status = 402, description = "Storage limit refused the copy", body = ProblemDocument),
        (status = 403, description = "access.role_not_allowed; caller.person_only", body = ProblemDocument),
        (status = 404, description = "not_found.generic", body = ProblemDocument),
        (status = 409, description = "file.version_deleted; file.store_ended; space.archived; space.held; task.state_invalid; idempotency.in_progress", body = ProblemDocument),
        (status = 422, description = "validation.failed; file.too_large; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument),
        (status = 500, description = "server.internal", body = ProblemDocument),
        (status = 503, description = "storage.keys_unavailable", body = ProblemDocument),
    )
)]
pub(super) async fn restore<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<RestoreRequest>,
) -> Result<Json<RestoreResponse>, ApiProblem> {
    let target = resolve_file_restore(
        state.library(),
        &caller,
        FileAt {
            space: &path.space,
            file: &path.file,
        },
    )
    .await?;
    let keyed = keyed_write(
        &caller,
        key,
        ("POST", RESTORE_ROUTE, vec![target.space_id, target.file_id]),
        Some(&request),
    )?;
    let space = target.space_id.to_string();
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RestoreFile,
        target: CallTarget::Space(&space),
    };
    let result = match find_repeat::<ApiProblem>(state.library(), &call).await? {
        Some(recorded) => Written::Repeated(recorded),
        None => run_restore(&state, &caller, target, call, request.version).await?,
    };
    let completed = match result {
        Written::First(restored) => restored,
        Written::Repeated(outcome) => replay(&state, &caller, target, outcome).await?,
    };
    Ok(Json(completed.try_into()?))
}

async fn run_restore<S: WebApiState>(
    state: &S,
    caller: &Caller,
    target: FileRestoreTarget,
    call: WriteCall<'_>,
    number: i64,
) -> Result<Written<AgentFileCompleted>, ApiProblem> {
    let library = state.library();
    let prepared =
        match prepare_file_restore(library, state.file_streams(), caller, target, number).await {
            Ok(prepared) => prepared,
            Err(error) => {
                return match find_repeat::<ApiProblem>(library, &call).await? {
                    Some(outcome) => Ok(Written::Repeated(outcome)),
                    None => Err(error.into()),
                };
            }
        };
    let result = write_once(library, call, async |write| {
        let restored = restore_file(write, caller, prepared.clone()).await?;
        let version = Uuid::parse_str(&restored.store_id).map_err(anyhow::Error::from)?;
        let recorded = RecordedOutcome {
            status: 200,
            result_ids: vec![target.file_id, version],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((restored, recorded))
    })
    .await;
    if !matches!(result, Ok(Written::First(_))) {
        abandon_file_restore(library, &prepared).await;
    }
    result
}

async fn replay<S: WebApiState>(
    state: &S,
    caller: &Caller,
    target: FileRestoreTarget,
    outcome: RecordedOutcome,
) -> Result<AgentFileCompleted, ApiProblem> {
    let [file, version] = outcome.result_ids.as_slice() else {
        return Err(anyhow::anyhow!("Missing restored version identity").into());
    };
    if *file != target.file_id {
        return Err(anyhow::anyhow!("Restore outcome belongs to a different file").into());
    }
    Ok(repeat_file_restore(state.library(), caller, target, *version).await?)
}
