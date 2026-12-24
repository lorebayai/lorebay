use axum::extract::State;
use axum::{Json, Router, routing::get};
use lorebay_core::{
    ArchiveListing, Block, BlockKind, Cut, CutUnit, EntryKind, FileAt, FilePreview, LinesText,
    Mark, MarkdownText, PreviewError, PreviewText, Span, TableText, Token, get_file_preview,
    get_file_preview_listing, get_file_preview_text,
};
use lorebay_http::CALLER_BROWSER_ONLY;
use lorebay_problem::{Problem, ProblemDocument, ProblemMembers};
use serde::Serialize;
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::extract::ApiPath;
use crate::preview_grants::routes as grant_routes;
use crate::problems::{ApiProblem, PREVIEWS_NOT_READY};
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

#[derive(Clone, Debug, Serialize, ToSchema)]
#[serde(tag = "form", rename_all = "snake_case")]
pub(crate) enum PreviewTextResponse {
    Lines(TextLinesResponse),
    Markdown(MarkdownTextResponse),
    Table(TextTableResponse),
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TextLinesResponse {
    language: Option<String>,
    lines: Vec<TextLineResponse>,
    cut: Option<TextCutResponse>,
    hidden_runs: usize,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TextLineResponse {
    number: u64,
    spans: Vec<TextSpanResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TextSpanResponse {
    text: String,
    #[schema(value_type = Vec<String>)]
    marks: Vec<Mark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>, nullable = false)]
    token: Option<Token>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    href: Option<String>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct MarkdownTextResponse {
    blocks: Vec<BlockResponse>,
    cut: Option<TextCutResponse>,
    hidden_runs: usize,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct BlockResponse {
    #[serde(rename = "type")]
    #[schema(value_type = String)]
    kind: BlockKind,
    #[schema(no_recursion)]
    children: Vec<BlockResponse>,
    spans: Vec<TextSpanResponse>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    level: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    start: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    src: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(nullable = false)]
    rows: Option<Vec<Vec<Vec<TextSpanResponse>>>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TextTableResponse {
    sheets: Vec<TextSheetResponse>,
    cut: Option<TextCutResponse>,
    hidden_runs: usize,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TextSheetResponse {
    name: Option<String>,
    rows_total: u64,
    columns_total: u64,
    rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TextCutResponse {
    shown: u64,
    total: u64,
    unit: String,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct PreviewListingResponse {
    entries_total: u64,
    entries: Vec<ListedEntryResponse>,
    cut: Option<TextCutResponse>,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ListedEntryResponse {
    path: String,
    size: u64,
    /// `file` or `folder`.
    #[schema(value_type = String)]
    kind: EntryKind,
}

impl From<ArchiveListing> for PreviewListingResponse {
    fn from(listing: ArchiveListing) -> Self {
        Self {
            entries_total: listing.entries_total,
            entries: listing
                .entries
                .into_iter()
                .map(|entry| ListedEntryResponse {
                    path: entry.path,
                    size: entry.size,
                    kind: entry.kind,
                })
                .collect(),
            cut: listing.cut.map(Into::into),
        }
    }
}

impl From<PreviewText> for PreviewTextResponse {
    fn from(value: PreviewText) -> Self {
        match value {
            PreviewText::Lines(text) => Self::Lines(text.into()),
            PreviewText::Markdown(text) => Self::Markdown(text.into()),
            PreviewText::Table(text) => Self::Table(text.into()),
        }
    }
}

impl From<LinesText> for TextLinesResponse {
    fn from(text: LinesText) -> Self {
        Self {
            language: text.language,
            lines: text
                .lines
                .into_iter()
                .map(|line| TextLineResponse {
                    number: line.number,
                    spans: span_responses(line.spans),
                })
                .collect(),
            cut: text.cut.map(Into::into),
            hidden_runs: text.hidden_runs,
        }
    }
}

impl From<MarkdownText> for MarkdownTextResponse {
    fn from(text: MarkdownText) -> Self {
        Self {
            blocks: text.blocks.into_iter().map(Into::into).collect(),
            cut: text.cut.map(Into::into),
            hidden_runs: text.hidden_runs,
        }
    }
}

impl From<TableText> for TextTableResponse {
    fn from(text: TableText) -> Self {
        Self {
            sheets: text
                .sheets
                .into_iter()
                .map(|sheet| TextSheetResponse {
                    name: sheet.name,
                    rows_total: sheet.rows_total,
                    columns_total: sheet.columns_total,
                    rows: sheet.rows,
                })
                .collect(),
            cut: text.cut.map(Into::into),
            hidden_runs: text.hidden_runs,
        }
    }
}

impl From<Block> for BlockResponse {
    fn from(block: Block) -> Self {
        let cells = |row: Vec<Vec<Span>>| row.into_iter().map(span_responses).collect();
        Self {
            kind: block.kind,
            children: block.children.into_iter().map(Into::into).collect(),
            spans: span_responses(block.spans),
            level: block.level,
            start: block.start,
            src: block.src,
            rows: block.rows.map(|rows| rows.into_iter().map(cells).collect()),
        }
    }
}

impl From<Span> for TextSpanResponse {
    fn from(span: Span) -> Self {
        Self {
            text: span.text,
            marks: span.marks,
            token: span.token,
            href: span.href,
        }
    }
}

impl From<Cut> for TextCutResponse {
    fn from(cut: Cut) -> Self {
        Self {
            shown: cut.shown,
            total: cut.total,
            unit: unit_name(cut.unit).into(),
        }
    }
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
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("file" = String, Path), ("version" = String, Path)),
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
    .map_err(refusal)
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/text", operation_id = "get_file_preview_text",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("file" = String, Path), ("version" = String, Path)),
    responses(
        (status = 200, body = PreviewTextResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only or caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "previews.not_ready", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout or storage.keys_unavailable", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn text<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath((namespace, space, file, version)): ApiPath<(String, String, String, String)>,
) -> Result<Json<PreviewTextResponse>, ApiProblem> {
    get_file_preview_text(
        (state.library(), state.file_streams()),
        &caller,
        &namespace,
        FileAt {
            space: &space,
            file: &file,
        },
        &version,
    )
    .await
    .map(|text| Json(text.into()))
    .map_err(refusal)
}

#[utoipa::path(
    get, path = "/v1/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/listing", operation_id = "get_file_preview_listing",
    extensions(("x-internal" = json!(true))),
    params(("namespace" = String, Path, description = "The namespace's slug or ID"), ("space" = String, Path), ("file" = String, Path), ("version" = String, Path)),
    responses(
        (status = 200, body = PreviewListingResponse),
        (status = 401, description = "auth.unauthorized", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 402, description = "Caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 403, description = "caller.browser_only or caller policy refusal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 404, description = "not_found.generic", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 409, description = "previews.not_ready", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 501, description = "server.feature_unsupported", body = ProblemDocument, content_type = "application/problem+json"),
        (status = 503, description = "server.timeout or storage.keys_unavailable", body = ProblemDocument, content_type = "application/problem+json"),
    )
)]
pub(crate) async fn listing<S: WebApiState>(
    State(state): State<S>,
    ApiCaller(caller): ApiCaller,
    ApiPath((namespace, space, file, version)): ApiPath<(String, String, String, String)>,
) -> Result<Json<PreviewListingResponse>, ApiProblem> {
    get_file_preview_listing(
        (state.library(), state.file_streams()),
        &caller,
        &namespace,
        FileAt {
            space: &space,
            file: &file,
        },
        &version,
    )
    .await
    .map(|listing| Json(listing.into()))
    .map_err(refusal)
}

/// Mounts version preview state, text and listing reads, and grant routes on the Internal listener.
pub fn preview_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview",
            get(read::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/text",
            get(text::<S>),
        )
        .route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/listing",
            get(listing::<S>),
        )
        .merge(grant_routes())
}

pub(crate) fn refusal(error: PreviewError) -> ApiProblem {
    match error {
        PreviewError::BrowserOnly(detail) => ApiProblem::new(CALLER_BROWSER_ONLY, detail),
        PreviewError::File(error) => error.into(),
        PreviewError::NotReady { state, reason } => {
            let members = Map::from_iter([("state".to_owned(), Value::from(state))]);
            match ProblemMembers::try_from(members) {
                Ok(members) => Problem::builder()
                    .code(PREVIEWS_NOT_READY)
                    .detail("This preview is still being prepared.")
                    .members(members)
                    .reason(reason.map(String::into_boxed_str))
                    .build()
                    .into(),
                Err(error) => ApiProblem::internal(&error),
            }
        }
    }
}

fn span_responses(spans: Vec<Span>) -> Vec<TextSpanResponse> {
    spans.into_iter().map(Into::into).collect()
}

fn unit_name(unit: CutUnit) -> &'static str {
    match unit {
        CutUnit::Bytes => "bytes",
        CutUnit::Lines => "lines",
        CutUnit::Rows => "rows",
    }
}
