use axum::Router;
use axum::extract::FromRef;
use axum::routing::{delete, get, patch, post};
use lorebay_http::idempotency_layer;

use crate::AuthState;

pub fn routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/agents", get(agents::list))
        .route("/agents/{name}", delete(agents::revoke))
        .route("/namespaces/{namespace}/people", get(users::list))
        .route(
            "/namespaces/{namespace}/people/{person}",
            patch(people::change).delete(people::remove),
        )
        .route("/device-sign-in-request", post(device_sign_in::read))
        .route("/device-sign-in-decision", post(device_sign_in::decide))
        .route("/authorization-request", post(authorization::read))
        .route("/authorization-decision", post(authorization::decide))
        .route(
            "/sign-in",
            post(person_sign_in::log_in).delete(person_sign_in::log_out),
        )
        .route("/sign-in/refresh", post(person_sign_in::refresh))
        .layer(idempotency_layer())
}

/// Internal-only browser session routes, mounted behind the `sign_in` release gate.
pub fn session_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/me/sessions", post(sessions::create))
        .layer(idempotency_layer())
}

mod agents;
mod authorization;
mod device_sign_in;
mod people;
mod person_sign_in;
mod sessions;
mod users;
