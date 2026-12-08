use axum::Router;
use lorebay_http::idempotency_layer;

use crate::{
    WebApiState, agent_files, knowledge, namespaces, person_requests, space_members, spaces, tasks,
};

/// Exports API paths relative to the host's API prefix, without a fallback.
pub fn routes<S: WebApiState>() -> Router<S> {
    Router::new()
        .merge(namespaces::routes())
        .merge(spaces::routes())
        .merge(space_members::routes())
        .merge(tasks::routes())
        .merge(knowledge::routes())
        .merge(person_requests::routes())
        .merge(agent_files::routes())
        .layer(idempotency_layer())
}
