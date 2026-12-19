use axum::Router;
use lorebay_http::idempotency_layer;

use crate::{
    WebApiState, knowledge, namespaces, person_requests, personal_context, space_members, spaces,
    tasks,
};

/// Exports API paths relative to the host's API prefix, without a fallback.
pub fn routes<S: WebApiState>() -> Router<S> {
    gated_routes().merge(personal_context_routes())
}

/// Exports the surface-gated Web API paths relative to the host's API prefix.
pub fn gated_routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .merge(namespaces::routes())
        .merge(spaces::routes())
        .merge(space_members::routes())
        .merge(tasks::routes())
        .merge(knowledge::routes())
        .merge(person_requests::routes())
        .layer(idempotency_layer())
}

/// Exports the ungated Personal context paths relative to the host's API prefix.
pub fn personal_context_routes<S: WebApiState>() -> Router<S> {
    personal_context::routes()
}
