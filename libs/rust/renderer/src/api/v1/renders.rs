use std::time::Instant;

use axum::Json;
use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{FromRequest, Request, State};
use axum::http::header::{CONTENT_TYPE, TRAILER};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use futures_util::{StreamExt, stream};
use http_body::Frame;
use http_body_util::StreamBody;
use lorebay_http::{
    ProblemResponse, malformed, payload_too_large, unnamed_content_type, validation_failed,
};
use lorebay_messages::{Message, Value, message};
use lorebay_problem::{InvalidField, ProblemDocument};
use tracing::warn;
use utoipa::openapi::{KnownFormat, ObjectBuilder, RefOr, Schema, SchemaFormat, Type};
use utoipa::{PartialSchema, ToSchema};

use crate::config::LimitSettings;
use crate::job::{MAX_EXTENSION_CHARS, SandboxJob};
use crate::messages;
use crate::metrics::{RenderRecord, cut_outcome, job_error_outcome, recorded_bytes};
use crate::problems::{UnrenderableProblem, render_problem, unrenderable};
use crate::runtime::{CallBudget, JobError, RenderJob, Rendition, RenditionCut, render};
use crate::sidecar::ServiceState;
use crate::wire::{FACTS_TRAILER, JSON, JsonObject, OCTET_STREAM};
use crate::{
    Extract, Facts, FileKind, PreviewKind, REASON_SOURCE_TOO_LARGE, RenderRequest, RenditionKind,
    SIDECAR_KINDS,
};

/// Streams a rendition followed by its facts once the sandbox exits cleanly; an extract streams its JSON alone.
#[utoipa::path(post, path = "/v1/renders", request_body = RenderRequest, responses(
    (status = 200, description = "The rendition's pack, then the Lorebay-Facts trailer; or an extract's JSON", content((inline(RenditionPack) = "application/octet-stream"), (Extract = "application/json"))),
    (status = 400, description = "validation.malformed", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 413, description = "validation.payload_too_large", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 415, description = "validation.unsupported_media_type", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 422, description = "validation.failed or render.unrenderable", body = UnrenderableProblem, content_type = "application/problem+json"),
    (status = 500, description = "server.internal", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 502, description = "render.source_failed", body = ProblemDocument, content_type = "application/problem+json"),
    (status = 503, description = "render.busy or render.unavailable", body = ProblemDocument, content_type = "application/problem+json"),
))]
pub(crate) async fn post_render(State(state): State<ServiceState>, request: Request) -> Response {
    let limits = state.limits;
    let refused = |error| render_problem(error, limits.busy_retry_after);
    let started = Instant::now();
    let budget = CallBudget::new(state.shutdown.clone());
    let request = match budget
        .enforce(Json::<JsonObject<RenderRequest>>::from_request(
            request,
            &(),
        ))
        .await
    {
        Ok(Ok(Json(JsonObject(request)))) => request,
        Ok(Err(rejection)) => return rejected_json(rejection, limits.request_body),
        Err(error) => return refused(error),
    };
    let errors = invalid_fields(&request, limits.hidden_runs);
    if !errors.is_empty() {
        return ProblemResponse::from(validation_failed(errors)).into_response();
    }
    let (kind, rendition_kind) = (request.kind, request.rendition_kind);
    if request.size > largest_source(&limits, rendition_kind) {
        state
            .metrics
            .record_render(kind, rendition_kind, "unrenderable", started.elapsed());
        return unrenderable(REASON_SOURCE_TOO_LARGE);
    }
    execute_render(&state, request, budget, started, refused).await
}

async fn execute_render(
    state: &ServiceState,
    request: RenderRequest,
    budget: CallBudget,
    started: Instant,
    refused: impl FnOnce(JobError) -> Response,
) -> Response {
    let (attempt_id, kind, rendition_kind) =
        (request.attempt_id, request.kind, request.rendition_kind);
    match render(
        &state.capacity,
        &state.sandboxes,
        &state.sources,
        render_job(request, state),
        budget,
    )
    .await
    {
        Ok(rendition) => {
            let record = RenderRecord::new(state.metrics.clone(), kind, rendition_kind, started);
            match streamed(rendition, rendition_kind, record) {
                Ok(response) => response,
                Err(error) => refused(error.into()),
            }
        }
        Err(error) => {
            state.metrics.record_render(
                kind,
                rendition_kind,
                job_error_outcome(&error),
                started.elapsed(),
            );
            if !matches!(error, JobError::Busy | JobError::ShuttingDown) {
                warn!(%attempt_id, %error, "render failed");
            }
            refused(error)
        }
    }
}

struct RenditionPack;

impl PartialSchema for RenditionPack {
    fn schema() -> RefOr<Schema> {
        ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)))
            .into()
    }
}

impl ToSchema for RenditionPack {}

const SHA256_DIGITS: usize = 64;

fn facts_trailer(facts: &Facts) -> Result<HeaderMap, RenditionCut> {
    let json = serde_json::to_vec(facts)
        .map_err(|_| RenditionCut::new("could not encode the rendition's facts"))?;
    let encoded = URL_SAFE_NO_PAD.encode(json);
    let value = HeaderValue::try_from(encoded)
        .map_err(|_| RenditionCut::new("the rendition's facts are not a trailer value"))?;
    let mut trailers = HeaderMap::new();
    trailers.insert(FACTS_TRAILER, value);
    Ok(trailers)
}

fn largest_source(limits: &LimitSettings, rendition_kind: RenditionKind) -> u64 {
    match rendition_kind {
        RenditionKind::Extract => limits.largest_text_source,
        _ => limits.largest_source,
    }
}

fn invalid_fields(request: &RenderRequest, most_runs: usize) -> Vec<InvalidField> {
    let mut errors = Vec::new();
    if request.bound == 0 || request.bound > request.rendition_kind.bound_limit() {
        errors.push(invalid_field(
            "bound",
            message!(messages, "renderer-validation-failed-bound"),
        ));
    }
    errors.extend(hidden_run_errors(request, most_runs));
    if request
        .extension
        .as_ref()
        .is_some_and(|ext| ext.is_empty() || ext.chars().count() > MAX_EXTENSION_CHARS)
    {
        errors.push(invalid_field(
            "extension",
            message!(messages, "renderer-validation-failed-extension"),
        ));
    }
    if !SIDECAR_KINDS.contains(&request.kind) {
        errors.push(invalid_field(
            "kind",
            message!(messages, "renderer-validation-failed-kind"),
        ));
    } else if !offered(request.kind, request.file_kind, request.rendition_kind) {
        errors.push(invalid_field(
            "rendition_kind",
            message!(messages, "renderer-validation-failed-rendition-kind"),
        ));
    }
    errors
}

fn offered(kind: PreviewKind, file_kind: FileKind, rendition_kind: RenditionKind) -> bool {
    use FileKind as F;
    use RenditionKind as R;
    match kind {
        PreviewKind::Archive => matches!((file_kind, rendition_kind), (F::Archive, R::Listing)),
        PreviewKind::Media => matches!(
            (file_kind, rendition_kind),
            (F::Video, R::Playable | R::Sprite | R::Still) | (F::Audio, R::Playable)
        ),
        PreviewKind::Office => matches!(
            (file_kind, rendition_kind),
            (
                F::Document | F::Slides,
                R::Extract | R::Pages | R::Still | R::Text
            ) | (F::Spreadsheet, R::Extract | R::Text)
        ),
        PreviewKind::Page => matches!(
            (file_kind, rendition_kind),
            (F::Page, R::Scriptless | R::Still)
        ),
        PreviewKind::Pdf => matches!((file_kind, rendition_kind), (F::Pdf, R::Pages | R::Still)),
    }
}

/// The errors of `hidden_runs` and of the `text_sha256` that must come with them on every rendition but an extract,
/// which takes no runs and so needs no hash.
fn hidden_run_errors(request: &RenderRequest, most_runs: usize) -> Vec<InvalidField> {
    let mut errors = Vec::new();
    if request.hidden_runs.len() > most_runs
        || request.hidden_runs.iter().any(|run| run.start >= run.end)
    {
        errors.push(invalid_field(
            "hidden_runs",
            message!(
                messages,
                "renderer-validation-failed-hidden-runs",
                limit = Value::Number(i64::try_from(most_runs).unwrap_or(i64::MAX)),
            ),
        ));
    } else if request.rendition_kind == RenditionKind::Extract && !request.hidden_runs.is_empty() {
        errors.push(invalid_field(
            "hidden_runs",
            message!(messages, "renderer-validation-failed-extract-hidden-runs"),
        ));
    }
    if request
        .text_sha256
        .as_deref()
        .is_some_and(|hash| !is_sha256(hash))
    {
        errors.push(invalid_field(
            "text_sha256",
            message!(messages, "renderer-validation-failed-text-sha256"),
        ));
    } else if request.rendition_kind != RenditionKind::Extract
        && request.text_sha256.is_none()
        && !request.hidden_runs.is_empty()
    {
        errors.push(invalid_field(
            "text_sha256",
            message!(messages, "renderer-validation-failed-text-sha256-missing"),
        ));
    }
    errors
}

/// Whether `hash` is a SHA-256 as 64 lowercase hex digits.
fn is_sha256(hash: &str) -> bool {
    hash.len() == SHA256_DIGITS
        && hash
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn invalid_field(field: &str, detail: Message) -> InvalidField {
    InvalidField::builder()
        .field(field)
        .code("invalid")
        .detail(detail)
        .build()
}

fn rejected_json(rejection: JsonRejection, request_body: usize) -> Response {
    let problem = match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => payload_too_large(request_body),
        StatusCode::UNPROCESSABLE_ENTITY => validation_failed(vec![invalid_field(
            "body",
            message!(messages, "renderer-validation-failed-body"),
        )]),
        StatusCode::UNSUPPORTED_MEDIA_TYPE => unnamed_content_type(),
        _ => malformed(),
    };
    ProblemResponse::from(problem).into_response()
}

/// Streams the pack and then the facts trailer, or an extract's JSON alone, whose facts are always empty.
fn streamed(
    rendition: Rendition,
    rendition_kind: RenditionKind,
    record: RenderRecord,
) -> Result<Response, RenditionCut> {
    if rendition_kind == RenditionKind::Extract {
        let headers = [(CONTENT_TYPE, HeaderValue::from_static(JSON))];
        let bytes = recorded_bytes(rendition.bytes, record);
        return Ok((headers, Body::from_stream(bytes)).into_response());
    }
    let trailers = facts_trailer(&rendition.facts)?;
    let frames = stream::unfold(
        Some((rendition.bytes, trailers, record)),
        |state| async move {
            let (mut bytes, trailers, record) = state?;
            match bytes.next().await {
                Some(Ok(chunk)) => Some((Ok(Frame::data(chunk)), Some((bytes, trailers, record)))),
                Some(Err(error)) => {
                    record.finish(cut_outcome(&error));
                    Some((Err(error), None))
                }
                None => {
                    record.finish("ok");
                    Some((Ok(Frame::trailers(trailers)), None))
                }
            }
        },
    );
    let headers = [
        (CONTENT_TYPE, HeaderValue::from_static(OCTET_STREAM)),
        (TRAILER, HeaderValue::from_static(FACTS_TRAILER)),
    ];
    Ok((headers, Body::new(StreamBody::new(frames))).into_response())
}

/// The sandbox's job for `request`, its bound lowered to the renderer's `largest_output`: the server asks for a
/// kind's whole bound, so refusing a larger one would fail every preview.
fn render_job(request: RenderRequest, state: &ServiceState) -> RenderJob {
    let sandbox = SandboxJob::builder()
        .file_kind(request.file_kind)
        .rendition_kind(request.rendition_kind)
        .size(request.size)
        .bound(request.bound.min(state.limits.largest_output))
        .hidden_runs(request.hidden_runs)
        .text_sha256(request.text_sha256)
        .extension(request.extension)
        .limits(state.convert_limits)
        .build();
    RenderJob::builder()
        .attempt_id(request.attempt_id)
        .sandbox(sandbox)
        .source(request.source)
        .grant(request.grant)
        .chunks_at_once(state.limits.chunks_at_once)
        .build()
}
