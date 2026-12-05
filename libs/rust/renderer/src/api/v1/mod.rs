use axum::Router;
use axum::routing::post;

use crate::sidecar::ServiceState;

pub(super) mod renders;

pub(crate) fn router() -> Router<ServiceState> {
    Router::new().route("/renders", post(renders::post_render))
}
