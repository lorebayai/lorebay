use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use lorebay_core::{
    CallTarget, Export as ExportResponse, ExportRead, ExportScope, WriteCall, WriteOperation,
    Written, create_export_in, get_export, read_export_content, write_once,
};
use lorebay_http::{IdempotencyKey, RecordedOutcome, WriteResult};
use lorebay_problem::ProblemDocument;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::WebApiState;
use crate::extract::{ApiJson, ApiPath, ApiQuery, NamespaceCaller};
use crate::files::{content::range, headers::download_headers};
use crate::idempotency::{keyed_write, resolve_write_space};
use crate::problems::ApiProblem;

const EXPORTS: &str = "/namespaces/{namespace}/exports";

#[derive(Clone, Debug, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScopeRequest {
    space: Option<String>,
    org: Option<bool>,
}

impl ScopeRequest {
    fn scope(&self) -> Result<ExportScope<'_>, ApiProblem> {
        match (self.space.as_deref(), self.org) {
            (Some(space), None) if !space.trim().is_empty() => Ok(ExportScope::Space(space)),
            (None, Some(true)) => Ok(ExportScope::Namespace),
            _ => Err(ApiProblem::invalid(
                "scope",
                "invalid",
                "Choose a space or set org to true.",
            )),
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct ExportPath {
    export: String,
}

#[utoipa::path(
    post,
    path = "/v1/namespaces/{namespace}/exports",
    operation_id = "create_export",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("Idempotency-Key" = String, Header),
    ),
    request_body = ScopeRequest,
    responses(
        (status = 201, body = WriteResult<ExportResponse>),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; access.role_not_allowed; session.fresh_sign_in_required; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "export.running; a refusal's own code, for a conflict", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed; idempotency.key_reused; idempotency.key_expired", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; idempotency.in_progress", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
    )
)]
pub(crate) async fn create<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    key: Option<IdempotencyKey>,
    ApiJson(request): ApiJson<ScopeRequest>,
) -> Result<(StatusCode, Json<WriteResult<ExportResponse>>), ApiProblem> {
    caller.person()?;
    let scope = request.scope()?;
    let resolved = match scope {
        ExportScope::Space(space) if key.is_some() => Some(
            resolve_write_space(
                state.library(),
                &caller,
                space,
                WriteOperation::CreateExport,
            )
            .await?,
        ),
        _ => None,
    };
    let ids = resolved
        .iter()
        .map(|space| Uuid::parse_str(space))
        .collect::<Result<Vec<_>, _>>()
        .map_err(anyhow::Error::from)?;
    let scope = resolved.as_deref().map_or(scope, ExportScope::Space);
    let keyed = keyed_write(&caller, key, ("POST", EXPORTS, ids), Some(&request))?;
    let call = WriteCall {
        caller: &caller,
        keyed: keyed.as_ref(),
        operation: WriteOperation::CreateExport,
        target: match scope {
            ExportScope::Space(space) => CallTarget::Space(space),
            ExportScope::Namespace => CallTarget::None,
        },
    };
    let export = match write_once(state.library(), call, async |write| {
        let export = create_export_in(write, &caller, scope, keyed.as_ref()).await?;
        let outcome = RecordedOutcome {
            status: 201,
            result_ids: vec![export.id],
            erasure_entry_id: None,
        };
        Ok::<_, ApiProblem>((export, outcome))
    })
    .await?
    {
        Written::First(export) => export,
        Written::Repeated(outcome) => {
            get_export(
                state.library(),
                &caller,
                ExportRead::Id(&outcome.result_ids[0].to_string()),
            )
            .await?
        }
    };
    Ok((StatusCode::CREATED, Json(WriteResult::done(export))))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/exports",
    operation_id = "get_export_by_scope",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("space" = Option<String>, Query, description = "The space slug"),
        ("org" = Option<bool>, Query, description = "True for the whole namespace"),
    ),
    responses(
        (status = 200, body = ExportResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 422, description = "validation.failed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
    )
)]
pub(crate) async fn by_scope<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiQuery(query): ApiQuery<ScopeRequest>,
) -> Result<Json<ExportResponse>, ApiProblem> {
    let scope = query.scope()?;
    Ok(Json(
        get_export(state.library(), &caller, ExportRead::Scope(scope)).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/exports/{export}",
    operation_id = "get_export",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("export" = String, Path, description = "The export ID"),
    ),
    responses(
        (status = 200, body = ExportResponse),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; export.not_starter; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
    )
)]
pub(crate) async fn by_id<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ExportPath>,
) -> Result<Json<ExportResponse>, ApiProblem> {
    Ok(Json(
        get_export(state.library(), &caller, ExportRead::Id(&path.export)).await?,
    ))
}

#[utoipa::path(
    get,
    path = "/v1/namespaces/{namespace}/exports/{export}/content",
    operation_id = "get_export_content",
    params(
        ("namespace" = String, Path, description = "The namespace's slug or ID"),
        ("export" = String, Path, description = "The export ID"),
        ("Range" = Option<String>, Header, description = "A single byte range"),
    ),
    responses(
        (status = 200, description = "ZIP bytes", content_type = "application/zip", headers(
                ("Accept-Ranges" = String),
                ("Cache-Control" = String),
                ("Content-Disposition" = String),
                ("Content-Length" = u64),
                ("Content-Security-Policy" = String),
                ("X-Content-Type-Options" = String),
            )),
        (status = 206, description = "Selected ZIP bytes", content_type = "application/zip", headers(
                ("Accept-Ranges" = String),
                ("Cache-Control" = String),
                ("Content-Disposition" = String),
                ("Content-Length" = u64),
                ("Content-Range" = String),
                ("Content-Security-Policy" = String),
                ("X-Content-Type-Options" = String),
            )),
        (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 401, description = "auth.unauthorized; caller.account_deleted; cli_sign_in.ended; session.ended", body = ProblemDocument, content_type = "application/problem+json", headers(("WWW-Authenticate" = String))),
        (status = 402, description = "A refusal's own code, for a limit", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.person_only; export.not_starter; session.fresh_sign_in_required; a refusal's own code, for a rule", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "export.voided", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 408, description = "request.timeout", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout; storage.keys_unavailable", body = ProblemDocument, content_type = "application/problem+json", headers(("Retry-After" = u64))),
    )
)]
pub(crate) async fn content<S: WebApiState>(
    State(state): State<S>,
    NamespaceCaller(caller): NamespaceCaller,
    ApiPath(path): ApiPath<ExportPath>,
    headers: HeaderMap,
) -> Result<Response, ApiProblem> {
    let file = read_export_content(
        state.library(),
        state.file_streams(),
        &caller,
        &path.export,
        range(&headers),
    )
    .await?;
    let length = file
        .range
        .as_ref()
        .map_or(file.size, |range| range.end - range.start);
    let mut headers =
        download_headers(&file.file_name, length).map_err(|error| ApiProblem::internal(&error))?;
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/zip"),
    );
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-store"),
    );
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox"),
    );
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    let status = if let Some(range) = &file.range {
        headers.insert(
            header::CONTENT_RANGE,
            HeaderValue::from_str(&format!(
                "bytes {}-{}/{}",
                range.start,
                range.end - 1,
                file.size
            ))
            .map_err(|error| ApiProblem::internal(&error))?,
        );
        StatusCode::PARTIAL_CONTENT
    } else {
        StatusCode::OK
    };
    Ok((status, headers, Body::from_stream(file.bytes)).into_response())
}

pub(crate) fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(EXPORTS, get(by_scope::<S>).post(create::<S>))
        .route("/namespaces/{namespace}/exports/{export}", get(by_id::<S>))
        .route(
            "/namespaces/{namespace}/exports/{export}/content",
            get(content::<S>),
        )
}
