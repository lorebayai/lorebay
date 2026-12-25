use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::post;

use crate::sidecar::ServiceState;

pub(super) mod renders;

pub(crate) fn router(request_body: usize) -> Router<ServiceState> {
    let renders = post(renders::post_render).layer(DefaultBodyLimit::max(request_body));
    Router::new().route("/renders", renders)
}
