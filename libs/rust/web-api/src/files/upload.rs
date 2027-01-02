use axum::Json;
use axum::extract::{FromRequestParts, Path, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, TryStreamExt};
use lorebay_core::resolve_caller_namespace as read_namespace;
use lorebay_core::{
    AgentFileError, Caller, CompleteUploadError, CompletedUpload, FileAt, GoalError,
    KnowledgeError, LibraryState, RecordedFinding, SpaceAccessError, SpaceError, StartedAgentFile,
    StorePart, StoreReport, TenantError, complete_upload_in_write, find_repeat,
    prepare_agent_file_report, put_agent_file_part, read_started_agent_file,
    resolve_upload_report_target, settle_knowledge_report_access_refusal, upload_address_caller,
};
use lorebay_core::{CallTarget, WriteCall, WriteOperation, Written, write_once};
use lorebay_http::{AUTH_UNAUTHORIZED, HttpLimits, WriteOutcome, WriteResult, malformed};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_storage::StorageError;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use super::start::{FileAnswer, StoreAnswer};
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::knowledge::KnowledgeAttachResponse;
use crate::messages;
use crate::problems::ApiProblem;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct FilePath {
    pub space: String,
    pub file: String,
}

#[derive(Clone, Debug, Deserialize, IntoParams, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[into_params(parameter_in = Query)]
#[serde(deny_unknown_fields)]
pub(super) struct UploadQuery {
    /// The store ID returned by upload_file.
    store: String,
    /// The zero-based byte offset of the part.
    offset: Option<u64>,
    /// The total bytes sent when reporting completion.
    sent: Option<u64>,
    /// The upload address's own key, which sends parts and reads progress without a token.
    key: Option<String>,
}

/// Who sends a part: a bearer token's caller, or else the one the address's key stands for.
pub(super) enum UploadCaller {
    Address(Caller),
    Token(Caller),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct UploadProgress {
    outcome: WriteOutcome,
    namespace_id: String,
    space_id: String,
    file_id: String,
    store_id: String,
    received: u64,
}

impl UploadCaller {
    /// The address's request may go unread, so its reads leave the agent's departure notice.
    fn library(&self, state: &LibraryState) -> LibraryState {
        match self {
            Self::Address(_) => state.keeping_departures(),
            Self::Token(_) => state.clone(),
        }
    }

    /// A refusal of who may act can name people, so the address tells only of its bytes and the server.
    fn refusal(&self, error: AgentFileError) -> ApiProblem {
        let told = error.is_server_fault()
            || matches!(
                error,
                AgentFileError::LargerThanDeclared
                    | AgentFileError::PartChanged { .. }
                    | AgentFileError::PartMisaligned
                    | AgentFileError::PartTooLarge { .. }
                    | AgentFileError::StoreIncomplete { .. }
            );
        match self {
            Self::Address(_) if !told => dead_address(),
            _ => error.into(),
        }
    }
}

impl<S: WebApiState> FromRequestParts<S> for UploadCaller {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Response> {
        match address_key(parts) {
            Some((store, key)) => key_caller(parts, state, (&store, &key))
                .await
                .map(Self::Address),
            None => NamespaceCaller::from_request_parts(parts, state)
                .await
                .map(|NamespaceCaller(caller)| Self::Token(caller)),
        }
    }
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum ReportAnswer {
    File(Box<FileAnswer>),
    Finding(Box<WriteResult<RecordedFinding>>),
    Knowledge(Box<KnowledgeAttachResponse>),
    Store(Box<StoreAnswer>),
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
    operation_id = "upload_file_content",
    description = "Sends parts, reads progress, or reports completion of an upload_file. Supply exactly one of offset or sent. A person's store takes a bearer token from the sign-in that started it. For an agent's store, the upload address key can send parts or read progress; a report takes the token.",
    security(("bearer" = []), ()),
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7, if supplied"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Item index from 0 through 2147483647, if supplied"),
        UploadQuery,
    ),
    request_body(
        content(("application/octet-stream")),
        description = "With offset, send an empty body to read progress or send raw part bytes as application/octet-stream. A part can be up to the server's part size. Before the last part, send whole frames and at least 5 MiB. With sent, send an empty body and omit Content-Length or set it to the literal 0."
    ),
    responses(
        (status = 200, description = "The store's IDs and bytes received so far.", body = UploadProgress),
        (status = 201, description = "The completed file, finding, Knowledge version or proposal, or a staged open store. A multi-file Knowledge call omits the top-level file and lands on the last report.", body = ReportAnswer),
        (status = 400, description = "validation.malformed (invalid query, a nonempty report body, or a report Content-Length other than 0)", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized (also an upload address that no longer works); caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "file.part_changed; file.store_ended; file.store_incomplete; file.store_name_taken; file.version_deleted; goal.check_changed; goal.check_wording_removed; goal.state_invalid; knowledge.entry_removed; knowledge.rules_limit_reached; knowledge.version_changed; space.archived; task.canceled; task.failed; task.not_holder; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "file.larger_than_declared; validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "file.secret_found; file.scan_unfinished; file.part_misaligned; validation.failed (sent below the received bytes, or malformed Idempotency-Key or Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "request.too_many_uploads (too many part uploads open for the caller)", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; storage.keys_unavailable; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(super) async fn upload<S: WebApiState>(
    State(state): State<S>,
    sender: UploadCaller,
    ApiPath(path): ApiPath<FilePath>,
    ApiQuery(query): ApiQuery<UploadQuery>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let (UploadCaller::Address(caller) | UploadCaller::Token(caller)) = &sender;
    let at = FileAt {
        space: &path.space,
        file: &path.file,
    };
    match (query.offset, query.sent) {
        (Some(offset), None) => {
            let busy = HttpLimits::of(request.extensions()).retry_busy;
            let _slot = state.upload_slots().take(caller, busy)?;
            let body = request
                .into_body()
                .into_data_stream()
                .map_err(|error| StorageError::Other(error.into()))
                .boxed();
            let progress = put_agent_file_part(
                &sender.library(state.library()),
                state.file_streams(),
                caller,
                StorePart {
                    at,
                    store: &query.store,
                    offset,
                },
                body,
            )
            .await
            .map_err(|error| sender.refusal(error))?;
            Ok(Json(UploadProgress {
                outcome: WriteOutcome::Done,
                namespace_id: caller.tenant_id.clone(),
                space_id: progress.space_id,
                file_id: progress.file_id,
                store_id: progress.store_id,
                received: progress.received,
            })
            .into_response())
        }
        (None, Some(sent)) => report(&state, caller, (&path, &query, sent), request).await,
        _ => Err(malformed().into()),
    }
}

/// The store and key of a part sent without a token; a report always takes one.
fn address_key(parts: &Parts) -> Option<(String, String)> {
    if parts.headers.contains_key(header::AUTHORIZATION) {
        return None;
    }
    let Query(query) = Query::<UploadQuery>::try_from_uri(&parts.uri).ok()?;
    let part = query.offset.is_some() && query.sent.is_none();
    Some((query.store, query.key.filter(|_| part)?))
}

/// The key sends bytes and nothing else, so it records no activity and carries no delivery.
async fn key_caller<S: WebApiState>(
    parts: &mut Parts,
    state: &S,
    (store, key): (&str, &str),
) -> Result<Caller, Response> {
    let Ok(Path((namespace, space, file))) =
        Path::<(String, String, String)>::from_request_parts(parts, state).await
    else {
        return Err(dead_address().into_response());
    };
    let at = FileAt {
        space: &space,
        file: &file,
    };
    let caller = upload_address_caller(state.library(), at, store, key)
        .await
        .map_err(|error| ApiProblem::from(error).into_response())?
        .ok_or_else(|| dead_address().into_response())?;
    read_namespace(state.library(), &caller, &namespace)
        .await
        .map_err(|error| match error {
            TenantError::Caller(_) | TenantError::NotFound => dead_address().into_response(),
            error => ApiProblem::from(error).into_response(),
        })?;
    Ok(caller)
}

fn dead_address() -> ApiProblem {
    ApiProblem::new(
        AUTH_UNAUTHORIZED,
        message!(messages, "web-api-file-upload-dead-address"),
    )
}

async fn empty_report(request: Request) -> Result<(), ApiProblem> {
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .is_some_and(|value| value != "0")
    {
        return Err(malformed().into());
    }
    let mut body = request.into_body().into_data_stream();
    while let Some(chunk) = body.next().await {
        let chunk = chunk.map_err(|error| ApiProblem::internal(&error))?;
        if !chunk.is_empty() {
            return Err(malformed().into());
        }
    }
    Ok(())
}

async fn report<S: WebApiState>(
    state: &S,
    caller: &Caller,
    (path, query, sent): (&FilePath, &UploadQuery, u64),
    request: Request,
) -> Result<Response, ApiProblem> {
    let (mut parts, body) = request.into_parts();
    let key = Option::<IdempotencyKey>::from_request_parts(&mut parts, state)
        .await
        .unwrap_or_else(|never| match never {});
    empty_report(Request::from_parts(parts, body)).await?;
    let (space, file) =
        resolve_report_target(state, caller, path, &query.store, key.is_some()).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
        if key.is_some() {
            vec![
                Uuid::parse_str(&space).map_err(anyhow::Error::from)?,
                Uuid::parse_str(&file).map_err(anyhow::Error::from)?,
            ]
        } else {
            Vec::new()
        },
    );
    let keyed = keyed_write(caller, key, call, Some(&(&query.store, sent)))?;
    let call = WriteCall {
        caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::CompleteAgentFile,
        target: CallTarget::Object(lorebay_core::TargetKind::File, &file),
    };
    let report = StoreReport {
        at: Some(FileAt {
            space: &space,
            file: &file,
        }),
        store: &query.store,
        sent,
    };
    lorebay_http::record_write_operation(WriteOperation::CompleteAgentFile.as_str());
    lorebay_http::record_write_target(Uuid::parse_str(&file).ok());
    if key.is_some() {
        authorize_report_key(state, &call, &report).await?;
    }
    let written = finish_report(state, caller, report, call).await?;
    completed_report_response(state, caller, written).await
}

async fn authorize_report_key<S: WebApiState>(
    state: &S,
    call: &WriteCall<'_>,
    report: &StoreReport<'_>,
) -> Result<(), ApiProblem> {
    let result =
        lorebay_core::authorize_repeat(state.library(), call.caller, call.operation, call.target)
            .await;
    if let Err(SpaceError::Access(ref refusal)) = result {
        settle_knowledge_report_access_refusal(state.library(), call.caller, report, refusal)
            .await?;
    }
    result.map_err(Into::into)
}

async fn completed_report_response<S: WebApiState>(
    state: &S,
    caller: &Caller,
    written: Written<CompletedUpload>,
) -> Result<Response, ApiProblem> {
    let completed = match written {
        Written::First(completed) => completed,
        Written::Repeated(outcome) => match read_started_agent_file(
            state.library(),
            caller,
            &outcome.result_ids[0].to_string(),
        )
        .await?
        {
            StartedAgentFile::Completed(file) => CompletedUpload::Task(file),
            StartedAgentFile::Finding(finding) => CompletedUpload::Finding(finding),
            StartedAgentFile::Knowledge(upload) => CompletedUpload::Knowledge(upload),
            StartedAgentFile::Staged(store) => CompletedUpload::Staged(store),
            StartedAgentFile::Open(_) => {
                return Err(anyhow::anyhow!("Recorded file report is incomplete").into());
            }
        },
    };
    match completed {
        CompletedUpload::Staged(store) => Ok((
            StatusCode::CREATED,
            Json(ReportAnswer::Store(Box::new(store.try_into()?))),
        )
            .into_response()),
        CompletedUpload::Task(file) => Ok((
            StatusCode::CREATED,
            Json(ReportAnswer::File(Box::new(FileAnswer::try_from(file)?))),
        )
            .into_response()),
        CompletedUpload::Finding(finding) => Ok((
            StatusCode::CREATED,
            Json(ReportAnswer::Finding(Box::new(WriteResult::done(*finding)))),
        )
            .into_response()),
        CompletedUpload::Knowledge(upload) => Ok((
            StatusCode::CREATED,
            Json(ReportAnswer::Knowledge(Box::new((*upload).try_into()?))),
        )
            .into_response()),
    }
}

async fn resolve_report_target<S: WebApiState>(
    state: &S,
    caller: &Caller,
    path: &FilePath,
    store: &str,
    keyed: bool,
) -> Result<(String, String), ApiProblem> {
    if !keyed {
        return Ok((path.space.clone(), path.file.clone()));
    }
    Ok(resolve_upload_report_target(
        state.library(),
        caller,
        FileAt {
            space: &path.space,
            file: &path.file,
        },
        store,
    )
    .await?)
}

async fn finish_report<S: WebApiState>(
    state: &S,
    caller: &Caller,
    report: StoreReport<'_>,
    call: WriteCall<'_>,
) -> Result<Written<CompletedUpload>, ApiProblem> {
    if let Some(outcome) = find_repeat::<ApiProblem>(state.library(), &call).await? {
        return Ok(Written::Repeated(outcome));
    }
    let store = report.store;
    let prepared =
        prepare_agent_file_report(state.library(), state.file_streams(), caller, report).await?;
    let store_id = Uuid::parse_str(store).map_err(anyhow::Error::from)?;
    // Complete and claim the idempotency key in one transaction so a reused key cannot publish.
    let written = write_once(state.library(), call, async |write| {
        let result = complete_upload_in_write(write, caller, prepared).await?;
        let status = match &result {
            Ok(_) => 201_u16,
            Err(
                CompleteUploadError::Goal(GoalError::NotFound)
                | CompleteUploadError::Knowledge(
                    KnowledgeError::NotFound | KnowledgeError::Access(SpaceAccessError::NotFound),
                ),
            ) => 404_u16,
            Err(
                CompleteUploadError::Goal(GoalError::RoleNotAllowed(_))
                | CompleteUploadError::Knowledge(KnowledgeError::Access(
                    SpaceAccessError::PermissionRequired,
                )),
            ) => 403_u16,
            Err(
                CompleteUploadError::Goal(GoalError::Validation { .. })
                | CompleteUploadError::Knowledge(KnowledgeError::Input(_)),
            ) => 422_u16,
            Err(_) => 409_u16,
        };
        let outcome = RecordedOutcome {
            status,
            result_ids: vec![store_id],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((result, outcome))
    })
    .await?;
    match written {
        Written::First(Ok(completed)) => Ok(Written::First(completed)),
        Written::First(Err(refusal)) => Err(refusal.into()),
        Written::Repeated(outcome) => Ok(Written::Repeated(outcome)),
    }
}
