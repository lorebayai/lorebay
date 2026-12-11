use axum::Router;
use axum::extract::FromRef;
use axum::routing::{get, patch, post};
use lorebay_http::idempotency_layer;

use crate::AuthState;

pub use openapi::openapi;

pub fn routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/namespaces/{namespace}/agents", get(agents::list))
        .route(
            "/namespaces/{namespace}/agents/{agent}/disconnect",
            post(agents::disconnect),
        )
        .route(
            "/namespaces/{namespace}/people",
            get(users::list).post(setup_links::accept),
        )
        .route(
            "/namespaces/{namespace}/people/{person}",
            patch(people::change).delete(people::remove),
        )
        // TODO(#561): Remove legacy consent routes after the shared page migration.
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
        .route("/me/setup-links/by-code", get(setup_links::read))
        .route("/me/username/accept", post(username::accept))
        .layer(idempotency_layer())
}

/// Internal-only CLI sign-in device approval routes, mounted behind the `cli_sign_in` release gate.
pub fn cli_sign_in_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/me/device-requests/{user_code}",
            get(device_sign_in::read).post(device_sign_in::decide),
        )
        .layer(idempotency_layer())
}

/// Internal-only consent routes, mounted behind the `oauth` release gate.
pub fn consent_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/me/sign-in-requests/authorize",
            get(authorization::get_sign_in_request),
        )
        .route(
            "/namespaces/{namespace}/sign-ins",
            post(authorization::create_sign_in),
        )
        .layer(idempotency_layer())
}

mod agents;
mod authorization;
mod device_sign_in;
mod openapi;
mod people;
mod person_sign_in;
mod sessions;
mod setup_links;
mod username;
mod users;
