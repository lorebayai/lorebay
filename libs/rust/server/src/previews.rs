use std::future::ready;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::rejection::PathRejection;
use axum::extract::{Path, State};
use axum::http::header::{self, HeaderName};
use axum::http::{HeaderMap, HeaderValue, Method};
use axum::middleware::map_response;
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};
use lorebay_auth::{WEB_API_SURFACE, bearer};
use lorebay_core::{PREVIEWS_SURFACE, RICH_PREVIEWS_SURFACE, read_render_source};
use lorebay_database::RetentionRule;
use lorebay_http::{
    ProblemResponse, ProblemSettings, RouteLimits, apply_limits, apply_problems,
    feature_unsupported, method_not_allowed, server_internal,
};
use lorebay_problem::{ErrorCode, ExitCodes, Problem};
use lorebay_types::Surface;
use lorebay_web_api::{WebApiState, preview_image_routes, preview_media_routes};
use uuid::Uuid;

use crate::AppState;
use crate::release_gate::{closed, gate};

pub(crate) fn operation_routes(state: &AppState) -> Router<AppState> {
    let routes = Router::new()
        // TODO(#589): read preview listings.
        .route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/listing",
            any(unsupported),
        );
    closed(routes, state, PREVIEWS_SURFACE, Some(WEB_API_SURFACE))
}

pub(crate) fn retention_rules() -> Vec<RetentionRule> {
    vec![
        RetentionRule::builder()
            .table("preview_grant")
            .age_column("expires_at")
            .window(Duration::from_secs(24 * 60 * 60))
            .build(),
    ]
}

pub(crate) fn routes(state: &AppState) -> Router<AppState> {
    let routes = Router::new()
        // TODO(#589): serve page previews.
        .route("/previews/{token}/pages/{n}", any(unsupported))
        // TODO(#589): serve page strips.
        .route("/previews/{token}/pages/{n}/strip", any(unsupported))
        // TODO(#589): serve preview sprites.
        .route("/previews/{token}/sprite", any(unsupported))
        // TODO(#589): serve live previews.
        .route("/previews/{token}/live", any(rich_unsupported))
        // TODO(#589): serve preview tabs.
        .route("/previews/{token}/tab", any(rich_unsupported))
        // TODO(#589): renew preview tabs.
        .route("/previews/{token}/tab/renewals", any(rich_unsupported))
        .merge(grant_routes(
            state,
            preview_image_routes(),
            PREVIEWS_SURFACE,
        ))
        .merge(grant_routes(
            state,
            preview_media_routes(),
            RICH_PREVIEWS_SURFACE,
        ));
    let routes = apply_problems(
        routes,
        ProblemSettings::builder()
            .exit_codes(ExitCodes::Omit)
            .host(state.library().settings().server_name.clone())
            .build(),
    );
    with_preview_headers(routes, state)
}

pub(crate) fn render_routes() -> Router<AppState> {
    let routes = Router::new().route("/render-sources/{attempt_id}", get(render_source));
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
const PREVIEW_HEADERS: [(HeaderName, &str); 4] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::REFERRER_POLICY, "no-referrer"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (
        header::CONTENT_SECURITY_POLICY,
        "sandbox; default-src 'none'",
    ),
];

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
    // One answer for every refusal, so it never tells whether an attempt or a file exists.
    let refused = || {
        let problem = Problem::builder()
            .code(GRANT_REFUSED)
            .detail("This render attempt can't read its source.");
        ProblemResponse::from(problem.build())
    };
    let (Ok(Path(attempt)), Some(grant)) = (attempt, bearer(&headers)) else {
        return Err(refused());
    };
    let (size, bytes) = read_render_source(state.library(), state.file_streams(), attempt, &grant)
        .await
        .map_err(|error| {
            tracing::error!(%error, "could not read a render source");
            server_internal()
        })?
        .ok_or_else(refused)?;
    let headers = [
        (header::CONTENT_TYPE, "application/octet-stream".to_owned()),
        (header::CONTENT_LENGTH, size.to_string()),
        (header::CACHE_CONTROL, "no-store".to_owned()),
    ];
    Ok((headers, Body::from_stream(bytes)).into_response())
}

async fn method_refused(method: Method) -> ProblemResponse {
    // The path holds the token, so the sentence names no path.
    method_not_allowed("This preview", &method).into()
}

fn with_preview_headers(routes: Router<AppState>, state: &AppState) -> Router<AppState> {
    // Under the web base a preview shares the app's origin, so a second policy sandboxes it.
    let shares_web_origin = state.bases.previews.is_none();
    routes.layer(map_response(move |mut response: Response| {
        let headers = response.headers_mut();
        for (name, value) in PREVIEW_HEADERS {
            headers.insert(name, HeaderValue::from_static(value));
        }
        if shares_web_origin {
            let sandbox = HeaderValue::from_static("sandbox");
            headers.append(header::CONTENT_SECURITY_POLICY, sandbox);
        }
        ready(response)
    }))
}

async fn rich_unsupported() -> ProblemResponse {
    feature_unsupported("rich_previews").into()
}

async fn unsupported() -> ProblemResponse {
    feature_unsupported("previews").into()
}
