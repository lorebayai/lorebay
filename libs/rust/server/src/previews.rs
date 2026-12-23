use std::future::ready;
use std::time::Duration;

use axum::Router;
use axum::http::header::{self, HeaderName};
use axum::http::{HeaderValue, Method};
use axum::middleware::map_response;
use axum::response::Response;
use axum::routing::any;
use lorebay_auth::WEB_API_SURFACE;
use lorebay_core::PREVIEWS_SURFACE;
use lorebay_database::RetentionRule;
use lorebay_http::{
    ProblemResponse, ProblemSettings, RouteLimits, apply_limits, apply_problems,
    feature_unsupported, method_not_allowed,
};
use lorebay_problem::ExitCodes;
use lorebay_web_api::{WebApiState, preview_image_routes};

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
        // TODO(#589): serve preview media.
        .route("/previews/{token}/media", any(rich_unsupported))
        // TODO(#589): serve live previews.
        .route("/previews/{token}/live", any(rich_unsupported))
        // TODO(#589): serve preview tabs.
        .route("/previews/{token}/tab", any(rich_unsupported))
        // TODO(#589): renew preview tabs.
        .route("/previews/{token}/tab/renewals", any(rich_unsupported))
        .merge(image_routes(state));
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
    // TODO(#589): serve the render source route.
    Router::new()
}

const PREVIEW_HEADERS: [(HeaderName, &str); 4] = [
    (header::CACHE_CONTROL, "no-store"),
    (header::REFERRER_POLICY, "no-referrer"),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (
        header::CONTENT_SECURITY_POLICY,
        "sandbox; default-src 'none'",
    ),
];

fn image_routes(state: &AppState) -> Router<AppState> {
    // No media type is listed, so any body is refused.
    let limits = RouteLimits::builder().media_types(Vec::new()).build();
    let routes =
        apply_limits(preview_image_routes(), limits).method_not_allowed_fallback(method_refused);
    gate(routes, state, PREVIEWS_SURFACE, None)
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
