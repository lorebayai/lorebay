use axum::Router;

use crate::AppState;

pub(crate) fn routes() -> Router<AppState> {
    // TODO(#355): serve the preview route.
    Router::new()
}
