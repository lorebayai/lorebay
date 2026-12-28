use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::{StreamExt, stream};
use lorebay_core::{
    AgentFileCompleted, AgentFileName, AgentFileRole, AgentFileStore, AgentFileSummary,
    AgentFileText, AgentFileTextError, FileAdder, FileAt, NewAgentFile, NewAgentFileStore,
    StartedAgentFile, StorePart, StoreReport, TaskTarget, put_agent_file_part,
    read_started_agent_file, report_agent_file, start_agent_file_store, store_start_upload_refusal,
};
use lorebay_core::{CallTarget, WriteCall, WriteOperation, Written, write_once};
use lorebay_http::WriteOutcome;
use lorebay_http::{ApiTime, feature_unsupported};
use lorebay_http::{IdempotencyKey, RecordedOutcome};
use lorebay_messages::message;
use lorebay_problem::ProblemDocument;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::INLINE_START_BODY;
use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, NamespaceCaller};
use crate::idempotency::keyed_write;
use crate::messages;
use crate::problems::ApiProblem;
use crate::tasks::{ApiAgentFileRole, ApiFileVersionState, TaskPath, resolve_task_write};
use crate::times::api_time;

#[derive(Clone, Debug, Deserialize, ToSchema, TypedBuilder, Serialize)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(super) struct StartRequest {
    name: String,
    /// The file's size in bytes. Required without `content`, and ignored with it.
    size: Option<u64>,
    #[serde(default)]
    #[schema(value_type = ApiAgentFileRole, default = "requested")]
    role: AgentFileRole,
    /// Required for an agent's upload.
    description: Option<String>,
    text: Option<String>,
    #[serde(default)]
    #[schema(default = false)]
    capture: bool,
    content: Option<String>,
    encoding: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FileRef {
    id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct StoreAnswer {
    outcome: WriteOutcome,
    id: String,
    namespace_id: String,
    space_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    task_id: Option<Secret<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    goal_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    check_id: Option<String>,
    file: FileRef,
    #[serde(skip_serializing_if = "Option::is_none")]
    version: Option<u64>,
    declared_size: u64,
    received: u64,
    upload: String,
    state: &'static str,
    expires_at: ApiTime,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct FileAnswer {
    outcome: WriteOutcome,
    id: String,
    namespace_id: String,
    space_id: String,
    store_id: String,
    key: String,
    #[schema(required = true)]
    short_link: Option<String>,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    added_by: Option<FileAdder>,
    role: ApiAgentFileRole,
    #[schema(required = true)]
    text: Option<String>,
    size: i64,
    scanned: bool,
    version: u64,
    hash: String,
    state: ApiFileVersionState,
    created_at: ApiTime,
    completed_at: ApiTime,
    #[schema(value_type = String)]
    task_id: Secret<String>,
    task_title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    removed: Vec<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(untagged)]
enum StartAnswer {
    File(FileAnswer),
    Store(StoreAnswer),
}

impl TryFrom<AgentFileStore> for StoreAnswer {
    type Error = ApiProblem;

    fn try_from(store: AgentFileStore) -> Result<Self, Self::Error> {
        Ok(Self {
            removed: store.removed,
            outcome: WriteOutcome::Done,
            file: FileRef {
                id: store.file_id,
                key: store.key,
                short_link: store.short_link,
            },
            id: store.id,
            namespace_id: store.namespace_id,
            space_id: store.space_id,
            task_id: store.task_id,
            goal_id: store.goal_id,
            check_id: store.check_id,
            version: store.version,
            declared_size: store.declared_size,
            received: store.received,
            upload: store.upload,
            state: store.state,
            expires_at: api_time(store.expires_at)?,
        })
    }
}

impl TryFrom<AgentFileCompleted> for FileAnswer {
    type Error = ApiProblem;

    fn try_from(completed: AgentFileCompleted) -> Result<Self, Self::Error> {
        let file = completed.agent_file;
        let missing = || anyhow::anyhow!("Missing completed file field");
        Ok(Self {
            outcome: WriteOutcome::Done,
            id: file.id,
            namespace_id: completed.namespace_id,
            space_id: completed.space_id,
            store_id: completed.store_id,
            key: file.key,
            short_link: file.short_link,
            name: file.file_name.ok_or_else(missing)?,
            description: file.summary,
            added_by: file.added_by,
            role: file.role.ok_or_else(missing)?.into(),
            text: file.text,
            size: file.size.ok_or_else(missing)?,
            scanned: file.scanned.ok_or_else(missing)?,
            version: file.version.ok_or_else(missing)?,
            hash: file.hash.ok_or_else(missing)?,
            state: file.state.ok_or_else(missing)?.into(),
            created_at: api_time(file.created_at)?,
            completed_at: api_time(file.completed_at)?,
            task_id: completed.task_id,
            task_title: completed.task_title,
            removed: Vec::new(),
        })
    }
}

impl StartRequest {
    fn inline(&self, largest: u64) -> Result<Option<Vec<u8>>, ApiProblem> {
        decode_inline_content(
            self.content.as_deref(),
            self.encoding.as_deref(),
            (largest, ""),
        )
    }

    /// The file this start declares; `content` it came with is counted for its size.
    fn file(self, content: Option<&[u8]>, largest: u64) -> Result<NewAgentFileStore, ApiProblem> {
        let counted = content.map(|bytes| bytes.len() as u64);
        let size = counted.or(self.size).ok_or_else(|| {
            ApiProblem::invalid(
                "size",
                "required",
                message!(messages, "web-api-file-size-required"),
            )
        })?;
        let file = NewAgentFile::builder()
            .file_name(
                AgentFileName::try_from(self.name)
                    .map_err(|error| file_name_problem("name", &error))?,
            )
            .summary(
                self.description
                    .map(AgentFileSummary::try_from)
                    .transpose()
                    .map_err(|error| {
                        ApiProblem::invalid("description", "invalid", error.message())
                    })?,
            )
            .role(self.role)
            .text(
                self.text
                    .map(AgentFileText::try_from)
                    .transpose()
                    .map_err(|error| ApiProblem::invalid("text", "invalid", error.message()))?,
            )
            .build();
        if size > largest {
            return Err(lorebay_core::AgentFileError::FileTooLarge {
                name: String::from(file.file_name.clone()),
                size,
                limit: largest,
            }
            .into());
        }
        Ok(NewAgentFileStore { file, size })
    }
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload",
    operation_id = "upload_file",
    description = "Opens a file store for a task or publishes a file with inline content. A person with write access can add a separate file to a Planned, Working, Waiting, or Done task.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("task" = String, Path, description = "The task's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7, if supplied"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Item index from 0 through 2147483647, if supplied"),
    ),
    request_body(
        content = StartRequest,
        content_type = "application/json",
        description = "Supply content and encoding together for an inline upload. Encoding is utf-8 or base64. The decoded bytes must fit within the server's inline limit, and the server counts them. Without content, supply size. Capture defaults to false. Evidence copies are unavailable."
    ),
    responses(
        (status = 201, description = "An open store for a streamed upload, or the completed file for inline content.", body = StartAnswer),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; caller.account_stopped; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "file.store_ended; file.store_name_taken; file.version_deleted; task.canceled; task.failed; task.not_holder; task.state_invalid; space.held", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "file.secret_found; file.scan_unfinished; file.too_large; validation.failed (file metadata, inline content, or malformed Idempotency-Key or Idempotency-Item); idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "agent.too_many_writes", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64, description = "Seconds before retrying"))),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; storage.keys_unavailable; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(super) async fn start<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<TaskPath>,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<StartRequest, INLINE_START_BODY>,
) -> Result<Response, ApiProblem> {
    if request.capture {
        return Err(feature_unsupported("evidence copies").into());
    }
    let files = state.library().settings().core.files;
    let content = request.inline(files.inline_upload)?;
    if let Some(problem) = store_start_upload_refusal(state.library(), content.is_some()) {
        return Err(problem.into());
    }
    let input = request
        .clone()
        .file(content.as_deref(), files.largest_file)?;
    let (space, task, ids) = resolve_task_write(&state, &caller, &path, key).await?;
    let call = (
        "POST",
        "/v1/namespaces/{namespace}/spaces/{space}/tasks/{task}/upload",
        ids,
    );
    let keyed = keyed_write(&caller, key, call, Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::RegisterAgentFile,
        target: CallTarget::Object(lorebay_core::TargetKind::Task, &task),
    };
    if key.is_some() {
        lorebay_core::authorize_repeat(state.library(), &caller, call.operation, call.target)
            .await?;
    }
    let store = match write_once(state.library(), call, async |write| {
        let store = start_agent_file_store(
            write,
            state.file_streams(),
            &caller,
            TaskTarget {
                path_space: Some(&space),
                task_id: &task,
            },
            input,
        )
        .await?;
        let outcome = RecordedOutcome {
            status: 201_u16,
            result_ids: vec![Uuid::parse_str(&store.id).map_err(anyhow::Error::from)?],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((store, outcome))
    })
    .await?
    {
        Written::First(store) => StartedAgentFile::Open(store),
        Written::Repeated(outcome) => {
            read_started_agent_file(state.library(), &caller, &outcome.result_ids[0].to_string())
                .await?
        }
    };
    complete_start(&state, &caller, store, content).await
}

pub(crate) fn decode_inline_content(
    content: Option<&str>,
    encoding: Option<&str>,
    (largest, prefix): (u64, &str),
) -> Result<Option<Vec<u8>>, ApiProblem> {
    let content_field = || format!("{prefix}content");
    let encoding_field = || format!("{prefix}encoding");
    let bytes = match (content, encoding) {
        (None, None) => return Ok(None),
        (Some(content), Some("utf-8")) => content.as_bytes().to_vec(),
        (Some(content), Some("base64")) => BASE64_STANDARD.decode(content).map_err(|_| {
            ApiProblem::invalid(
                &content_field(),
                "invalid",
                message!(messages, "web-api-file-content-base64"),
            )
        })?,
        (None, Some(_)) => {
            return Err(ApiProblem::invalid(
                &content_field(),
                "required",
                message!(messages, "web-api-file-content-required"),
            ));
        }
        (Some(_), None) => {
            return Err(ApiProblem::invalid(
                &encoding_field(),
                "required",
                message!(messages, "web-api-file-encoding-required"),
            ));
        }
        (_, Some(_)) => {
            return Err(ApiProblem::invalid(
                &encoding_field(),
                "invalid",
                message!(messages, "web-api-file-encoding-invalid"),
            ));
        }
    };
    if bytes.len() as u64 > largest {
        return Err(ApiProblem::invalid(
            &content_field(),
            "too_large",
            message!(messages, "web-api-file-content-too-large"),
        ));
    }
    Ok(Some(bytes))
}

/// The refusal of a file's name, which names the file where Core's words name no subject.
pub(crate) fn file_name_problem(field: &str, error: &AgentFileTextError) -> ApiProblem {
    let detail = match error {
        AgentFileTextError::HiddenCharacters => {
            message!(messages, "web-api-file-name-hidden-characters")
        }
        _ => error.message(),
    };
    ApiProblem::invalid(field, "invalid", detail)
}

async fn complete_start<S: WebApiState>(
    state: &S,
    caller: &lorebay_core::Caller,
    store: StartedAgentFile,
    content: Option<Vec<u8>>,
) -> Result<Response, ApiProblem> {
    let store = match store {
        StartedAgentFile::Completed(file) => {
            return Ok((
                StatusCode::CREATED,
                Json(StartAnswer::File(file.try_into()?)),
            )
                .into_response());
        }
        StartedAgentFile::Finding(finding) => {
            return Ok((
                StatusCode::CREATED,
                Json(lorebay_http::WriteResult::done(*finding)),
            )
                .into_response());
        }
        StartedAgentFile::Open(store) => store,
    };
    let Some(content) = content else {
        let answer = StartAnswer::Store(StoreAnswer::try_from(store)?);
        return Ok((StatusCode::CREATED, Json(answer)).into_response());
    };
    let at = FileAt {
        space: &store.space_id,
        file: &store.file_id,
    };
    if store.received < store.declared_size {
        put_agent_file_part(
            state.library(),
            state.file_streams(),
            caller,
            StorePart {
                at: at.clone(),
                store: &store.id,
                offset: 0,
            },
            stream::iter([Ok(content.into())]).boxed(),
        )
        .await?;
    }
    let file = report_agent_file(
        state.library(),
        state.file_streams(),
        caller,
        StoreReport {
            at: Some(at),
            store: &store.id,
            sent: store.declared_size,
        },
    )
    .await?;
    let mut answer = FileAnswer::try_from(file)?;
    answer.removed = store.removed;
    let answer = StartAnswer::File(answer);
    Ok((StatusCode::CREATED, Json(answer)).into_response())
}
