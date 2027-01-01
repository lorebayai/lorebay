use std::future::ready;

use axum::Router;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::header::{self, HeaderName};
use axum::http::{HeaderMap, HeaderValue, Method};
use axum::middleware::map_response;
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get};
use lorebay_auth::bearer;
use lorebay_core::{
    PREVIEWS_SURFACE, RICH_PREVIEWS_SURFACE, read_render_source, read_store_render_source,
};
use lorebay_http::{
    ProblemResponse, RouteLimits, VALIDATION_METHOD_NOT_ALLOWED, apply_limits, apply_problems,
    record_server_error, server_internal,
};
use lorebay_messages::{Value, message};
use lorebay_problem::{ErrorCode, ExitCodes, Problem};
use lorebay_types::Surface;
use lorebay_web_api::{
    WebApiState, preview_image_routes, preview_live_routes, preview_media_routes,
    preview_tab_routes,
};
use uuid::Uuid;

use crate::release_gate::gate;
use crate::{AppState, messages};

pub(crate) fn routes(state: &AppState) -> Router<AppState> {
    let routes = Router::new()
        .merge(grant_routes(
            state,
            preview_image_routes(),
            PREVIEWS_SURFACE,
        ))
        .merge(grant_routes(
            state,
            preview_media_routes(),
            RICH_PREVIEWS_SURFACE,
        ))
        .merge(grant_routes(
            state,
            preview_live_routes(state.web_api.live_settings.clone()),
            RICH_PREVIEWS_SURFACE,
        ))
        .merge(grant_routes(
            state,
            preview_tab_routes(
                state.web_api.live_settings.clone(),
                state.web_api.tab_renewed_every.0,
            ),
            RICH_PREVIEWS_SURFACE,
        ));
    let routes = apply_problems(routes, state.problem_settings(ExitCodes::Omit));
    with_preview_headers(routes, state)
}

pub(crate) fn version_render_routes() -> Router<AppState> {
    render_source_router("/render-sources/{attempt_id}", get(render_source))
}

pub(crate) fn store_render_routes() -> Router<AppState> {
    render_source_router("/render-sources/stores/{store}", get(store_render_source))
}

fn render_source_router(path: &str, handler: MethodRouter<AppState>) -> Router<AppState> {
    let routes = Router::new().route(path, handler);
    // No media type is listed, so any body is refused.
    let limits = RouteLimits::builder().media_types(Vec::new()).build();
    apply_limits(routes, limits)
}

const GRANT_REFUSED: ErrorCode = ErrorCode {
    code: "render.grant_refused",
    status: 403,
    title: "Render attempt ended",
    exit_code: 1,
};
const PREVIEW_HEADERS: [(HeaderName, &str); 3] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::REFERRER_POLICY, "no-referrer"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
];
const STRICT_POLICY: &str = "sandbox; default-src 'none'";

/// Routes a grant's token opens, with the refusals they share, closed while `surface` isn't released.
fn grant_routes(state: &AppState, routes: Router<AppState>, surface: Surface) -> Router<AppState> {
    // No media type is listed, so any body is refused.
    let limits = RouteLimits::builder().media_types(Vec::new()).build();
    let routes = apply_limits(routes, limits).method_not_allowed_fallback(method_refused);
    gate(routes, state, surface, None)
}

/// The bytes of the version one render attempt reads, for the sidecar holding that attempt's grant.
async fn render_source(
    State(state): State<AppState>,
    attempt: Result<Path<Uuid>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, ProblemResponse> {
    let (Ok(Path(attempt)), Some(grant)) = (attempt, bearer(&headers)) else {
        return Err(grant_refused());
    };
    let found = read_render_source(state.library(), state.file_streams(), attempt, &grant).await;
    stream_render_source(found)
}

/// The bytes of the open store one extract attempt reads, for the sidecar holding that attempt's grant.
async fn store_render_source(
    State(state): State<AppState>,
    store: Result<Path<Uuid>, PathRejection>,
    headers: HeaderMap,
) -> Result<Response, ProblemResponse> {
    let (Ok(Path(store)), Some(grant)) = (store, bearer(&headers)) else {
        return Err(grant_refused());
    };
    let found =
        read_store_render_source(state.library(), state.file_streams(), store, &grant).await;
    stream_render_source(found)
}

fn grant_refused() -> ProblemResponse {
    // One answer for every refusal, so it never tells whether an attempt or a file exists.
    let problem = Problem::builder()
        .code(GRANT_REFUSED)
        .detail(message!(messages, "render-grant-refused"));
    ProblemResponse::from(problem.build())
}

fn stream_render_source(
    found: anyhow::Result<Option<(u64, lorebay_storage::ByteStream<'static>)>>,
) -> Result<Response, ProblemResponse> {
    let (size, bytes) = found
        .map_err(|error| {
            record_server_error("could not read a render source", error);
            server_internal()
        })?
        .ok_or_else(grant_refused)?;
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
        (header::CONTENT_LENGTH, size.to_string()),
        (header::CACHE_CONTROL, "no-store".to_owned()),
    ];
    Ok((headers, Body::from_stream(bytes)).into_response())
}

async fn method_refused(method: Method) -> ProblemResponse {
    // The path holds the token, so the sentence names no path.
    let method = Value::Text(method.to_string());
    let detail = message!(
        messages,
        "server-validation-method-not-allowed-preview",
        method = method
    );
    let problem = Problem::builder()
        .code(VALIDATION_METHOD_NOT_ALLOWED)
        .detail(detail);
    ProblemResponse::from(problem.build())
}

fn with_preview_headers(routes: Router<AppState>, state: &AppState) -> Router<AppState> {
    // Under the web base a preview shares the app's origin, so a second policy sandboxes it.
    let shares_web_origin = state.bases.previews.is_none();
    routes.layer(map_response(move |mut response: Response| {
        let headers = response.headers_mut();
        for (name, value) in PREVIEW_HEADERS {
            headers.insert(name, HeaderValue::from_static(value));
        }
        if !headers.contains_key(header::CONTENT_SECURITY_POLICY) {
            headers.insert(
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static(STRICT_POLICY),
            );
        }
        if shares_web_origin {
            let sandbox = HeaderValue::from_static("sandbox");
            headers.append(header::CONTENT_SECURITY_POLICY, sandbox);
        }
        ready(response)
    }))
}
