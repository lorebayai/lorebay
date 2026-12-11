use axum::Json;
use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use futures_util::{StreamExt, TryStreamExt};
use lorebay_core::{FileAt, StorePart, StoreReport, put_agent_file_part, report_agent_file};
use lorebay_http::malformed;
use lorebay_problem::ProblemDocument;
use lorebay_storage::StorageError;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use utoipa::{IntoParams, ToSchema};

use super::start::FileAnswer;
use crate::WebApiState;
use crate::extract::{ApiPath, ApiQuery, NamespaceCaller};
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
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct UploadProgress {
    received: u64,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/upload",
    operation_id = "upload_file_content",
    description = "Sends parts, reads progress, or reports completion of an upload_file. Supply exactly one of offset or sent.",
    params(
        ("namespace" = String, Path, description = "The namespace's slug"),
        ("space" = String, Path, description = "The space's slug or ID"),
        ("file" = String, Path, description = "The file's key or ID"),
        ("Idempotency-Key" = Option<String>, Header, nullable = false, description = "UUIDv7, if supplied"),
        ("Idempotency-Item" = Option<u32>, Header, nullable = false, description = "Item index from 0 through 2147483647, if supplied"),
        UploadQuery,
    ),
    request_body(
        content(("application/octet-stream")),
        description = "With offset, send an empty body to read progress or send raw part bytes as application/octet-stream. A part can be up to 8 MiB. Before the last part, send whole frames and at least 5 MiB. With sent, send an empty body and omit Content-Length or set it to the literal 0."
    ),
    responses(
        (status = 200, description = "The bytes received so far.", body = UploadProgress),
        (status = 201, description = "The completed file after reporting the sent bytes.", body = FileAnswer),
        (status = 400, description = "validation.malformed (invalid query, a nonempty report body, or a report Content-Length other than 0)", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended. Caller verification returns type, title, status, code, and errors.", body = Object, content_type = "application/problem+json",
            headers(("WWW-Authenticate" = String, description = "Bearer"))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "access.role_not_allowed; task.agent_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "file.part_changed; file.store_ended; file.store_incomplete; file.version_deleted", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "file.larger_than_declared; validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "file.part_misaligned; validation.failed (sent below the received bytes, or malformed Idempotency-Key or Idempotency-Item)", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 429, description = "request.too_many_uploads (four part uploads already open for the caller)", body = ProblemDocument, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "1 second"))),
        (status = 500, description = "server.internal. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; storage.keys_unavailable. Caller verification returns type, title, status, code, and errors. Typed problems from this server return type, title, status, code, detail, and exit_code. They include errors when there are field errors.", body = Object, content_type = "application/problem+json",
            headers(("Retry-After" = u64, description = "Seconds before retrying"))),
    )
)]
pub(super) async fn upload<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<FilePath>,
    ApiQuery(query): ApiQuery<UploadQuery>,
    request: Request,
) -> Result<Response, ApiProblem> {
    let at = FileAt {
        space: &path.space,
        file: &path.file,
    };
    match (query.offset, query.sent) {
        (Some(offset), None) => {
            let _slot = state.upload_slots().take(&caller)?;
            let body = request
                .into_body()
                .into_data_stream()
                .map_err(|error| StorageError::Other(error.into()))
                .boxed();
            let progress = put_agent_file_part(
                state.library(),
                state.file_streams(),
                &caller,
                StorePart {
                    at,
                    store: &query.store,
                    offset,
                },
                body,
            )
            .await?;
            Ok(Json(UploadProgress {
                received: progress.received,
            })
            .into_response())
        }
        (None, Some(sent)) => {
            empty_report(request).await?;
            let file = report_agent_file(
                state.library(),
                state.file_streams(),
                &caller,
                StoreReport {
                    at: Some(at),
                    store: &query.store,
                    sent,
                },
            )
            .await?;
            Ok((StatusCode::CREATED, Json(FileAnswer::try_from(file)?)).into_response())
        }
        _ => Err(malformed().into()),
    }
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
