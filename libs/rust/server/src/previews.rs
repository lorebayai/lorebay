use axum::Router;
use lorebay_database::RetentionRule;
use lorebay_renderer::Config;

use crate::AppState;

pub(crate) fn retention_rules(_config: &Config) -> Vec<RetentionRule> {
    // TODO(#589): register retention for lapsed `preview_grant` rows.
    Vec::new()
}

pub(crate) fn routes() -> Router<AppState> {
    // TODO(#589): serve the preview route.
    Router::new()
}

pub(crate) fn render_routes() -> Router<AppState> {
    // TODO(#589): serve the render source route.
    Router::new()
}
