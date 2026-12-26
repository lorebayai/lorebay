use std::convert::Infallible;

use axum::extract::FromRef;
use axum::routing::{MethodRouter, delete, get, patch, post};
use axum::{Extension, Router};

use lorebay_http::idempotency_layer;

use crate::{AuthState, SecondStepRoute};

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

/// Appearance settings reads and changes, mounted behind `web_api` and any of `appearance`, `single_key_shortcuts` or `profile`.
pub fn appearance_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            "/me/appearance",
            get(appearance::read).patch(appearance::change),
        )
        .layer(idempotency_layer())
}

pub(crate) mod account_delete;
pub(crate) mod appearance;
pub(crate) mod identities;
pub(crate) mod namespaces;
pub(crate) mod password;
pub(crate) mod profile;
pub(crate) mod sessions;

/// Changes a password from a setup code, a recovery session or Sign-in & security.
pub fn password_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    patch(password::change)
}

/// Previews or starts deleting the caller's own account, behind `account_deletion`.
pub fn delete_account_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    delete(account_delete::delete)
}

/// Reads ways to sign in, mounted behind `web_api` and `sign_in_security`.
pub fn list_identities_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    get(identities::list)
}

/// Refuses identity linking until social sign-in runs, behind `web_api`, `sign_in_security` and `social_sign_in`.
pub fn add_identity_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    post(identities::add).layer(idempotency_layer())
}

/// Refuses identity unlinking until social sign-in runs, behind `web_api` and `sign_in_security`.
pub fn remove_identity_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    delete(identities::remove).layer(idempotency_layer())
}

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
    delete(sessions::delete_current)
        .layer::<_, Infallible>(idempotency_layer())
        .layer(Extension(SecondStepRoute))
}

/// Ends browser sessions, with the Host applying the target-dependent release gate.
pub fn delete_session_route<S>() -> MethodRouter<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    delete(sessions::delete).layer(idempotency_layer())
}
