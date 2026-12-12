use axum::Router;
use axum::routing::any;
use lorebay_auth::WEB_API_SURFACE;
use lorebay_database::RetentionRule;
use lorebay_http::{ProblemResponse, ProblemSettings, apply_problems, feature_unsupported};
use lorebay_problem::ExitCodes;
use lorebay_renderer::Config;
use lorebay_types::Surface;
use lorebay_web_api::WebApiState;

use crate::AppState;
use crate::release_gate::gate;

pub(crate) fn operation_routes(state: &AppState) -> Router<AppState> {
    let routes = Router::new()
        // TODO(#589): issue preview grants.
        .route("/namespaces/{namespace}/preview-grants", any(unsupported))
        // TODO(#589): renew preview grants.
        .route(
            "/namespaces/{namespace}/preview-grants/renewals",
            any(unsupported),
        )
        // TODO(#589): read preview metadata.
        .route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview",
            any(unsupported),
        )
        // TODO(#589): read preview text.
        .route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/text",
            any(unsupported),
        )
        // TODO(#589): read preview listings.
        .route(
            "/namespaces/{namespace}/spaces/{space}/files/{file}/versions/{version}/preview/listing",
            any(unsupported),
        );
    gate(routes, state, Surface("previews"), Some(WEB_API_SURFACE))
}

pub(crate) fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    // TODO(#589): register retention for lapsed `preview_grant` rows.
    Vec::new()
}

pub(crate) fn routes(state: &AppState) -> Router<AppState> {
    let routes = Router::new()
        // TODO(#589): serve still previews.
        .route("/previews/{token}/still/{width}", any(unsupported))
        // TODO(#589): serve display previews.
        .route("/previews/{token}/display", any(unsupported))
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
        .route("/previews/{token}/tab/renewals", any(rich_unsupported));
    apply_problems(
        routes,
        ProblemSettings::builder()
            .exit_codes(ExitCodes::Omit)
            .host(state.library().settings().server_name.clone())
            .build(),
    )
}

pub(crate) fn render_routes() -> Router<AppState> {
    // TODO(#589): serve the render source route.
    Router::new()
}

async fn rich_unsupported() -> ProblemResponse {
    feature_unsupported("rich_previews").into()
}

async fn unsupported() -> ProblemResponse {
    feature_unsupported("previews").into()
}
