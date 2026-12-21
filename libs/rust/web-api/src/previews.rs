use axum::extract::State;
use axum::{Json, Router, routing::get};
use lorebay_core::{FileAt, FilePreview, PreviewError, get_file_preview};
use lorebay_http::CALLER_BROWSER_ONLY;
use lorebay_problem::ProblemDocument;
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::extract::ApiPath;
use crate::problems::ApiProblem;
use crate::{ApiCaller, WebApiState};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PreviewResponse {
    version_id: String,
    state: String,
    reason: Option<String>,
    detail: Option<String>,
    renditions: Vec<RenditionResponse>,
    facts: FactsResponse,
    changed_slides: Option<Vec<u32>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RenditionResponse {
    kind: String,
    state: String,
    reason: Option<String>,
    parts: u32,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FactsResponse {
    width: Option<u32>,
    height: Option<u32>,
    pages: Option<u32>,
    slide_hashes: Option<Vec<String>>,
    duration_ms: Option<u64>,
    rows: Option<u64>,
    columns: Option<u64>,
    sheets: Option<u32>,
    entries: Option<u64>,
    frame_interval_ms: Option<u64>,
    plays_from_source: Option<bool>,
}

impl From<FilePreview> for PreviewResponse {
    fn from(value: FilePreview) -> Self {
        let facts = value.facts;
        Self {
            version_id: value.version_id.to_string(),
            state: value.state.into(),
            reason: value.reason,
            detail: value.detail,
            renditions: value
                .renditions
                .into_iter()
                .map(|rendition| RenditionResponse {
                    kind: rendition.kind.into(),
                    state: rendition.state.into(),
                    reason: rendition.reason,
                    parts: rendition.parts,
                })
                .collect(),
            facts: FactsResponse {
                width: facts.width,
                height: facts.height,
                pages: facts.pages,
                slide_hashes: facts.slide_hashes,
                duration_ms: facts.duration_ms,
                rows: facts.rows,
                columns: facts.columns,
                sheets: facts.sheets,
                entries: facts.entries,
                frame_interval_ms: facts.frame_interval_ms,
                plays_from_source: facts.plays_from_source,
            },
            changed_slides: value.changed_slides,
        }
    }
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview", operation_id = "get_file_preview",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path), ("space" = String, Path), ("file" = String, Path), ("version" = String, Path)),
    responses(
        (status = 200, body = PreviewResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only or caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn read<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath((namespace, space, file, version)): ApiPath<(String, String, String, String)>,
) -> Result<Json<PreviewResponse>, ApiProblem> {
    get_file_preview(
        state.library(),
        &caller,
        &namespace,
        FileAt {
            space: &space,
            file: &file,
        },
        &version,
    )
    .await
    .map(|preview| Json(preview.into()))
    .map_err(|error| match error {
        PreviewError::BrowserOnly(detail) => ApiProblem::new(CALLER_BROWSER_ONLY, detail),
        PreviewError::File(error) => error.into(),
    })
}

/// Mounts version preview state reads on the Internal listener.
pub fn preview_routes<S: WebApiState>() -> Router<S> {
    Router::new().route(
        "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview",
        get(read::<S>),
    )
}
