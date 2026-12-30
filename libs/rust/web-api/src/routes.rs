use axum::Router;
use lorebay_core::RequestSizes;
use lorebay_http::idempotency_layer;

use crate::{
    WebApiState, exports, goals, knowledge, namespaces, person_requests, personal_context,
    space_members, spaces, tasks, write_keys,
};

/// Exports API paths relative to the host's API prefix, without a fallback.
pub fn routes<S: WebApiState>(sizes: &RequestSizes) -> Router<S> {
    Router::new()
        .merge(namespaces::routes())
        .merge(exports::routes())
        .merge(spaces::routes())
        .merge(space_members::routes())
        .merge(tasks::routes(sizes))
        .merge(knowledge::routes(sizes))
        .merge(goals::routes(sizes))
        .merge(person_requests::routes(sizes))
        .layer(idempotency_layer())
        .merge(personal_context::routes(sizes))
        .merge(write_keys::routes())
}
