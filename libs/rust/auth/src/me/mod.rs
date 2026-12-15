use axum::Router;
use axum::extract::FromRef;
use axum::routing::{MethodRouter, delete, get};

use lorebay_http::idempotency_layer;

use crate::AuthState;

pub(crate) use profile::{__path_read, AccountRecord};

/// Profile reads, mounted behind the `web_api` and `profile` release gates.
pub fn profile_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route("/me/profile", get(profile::read).patch(profile::change))
        .layer(idempotency_layer())
}

pub(crate) mod namespaces;
pub(crate) mod profile;
pub(crate) mod sessions;

/// Browser device reads, mounted behind `web_api` and `sign_in_security`.
pub fn list_sessions_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    get(sessions::list)
}

/// Ends the current browser session, behind `web_api` and `sign_in`.
pub fn delete_current_session_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    delete(sessions::delete_current).layer(idempotency_layer())
}

/// Ends browser sessions, with the Host applying the target-dependent release gate.
pub fn delete_session_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    delete(sessions::delete).layer(idempotency_layer())
}
