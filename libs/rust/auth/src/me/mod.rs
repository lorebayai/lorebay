use axum::Router;
use axum::extract::FromRef;
use axum::routing::get;

use crate::AuthState;

pub(crate) use profile::{__path_read, AccountRecord};

/// Profile reads, mounted behind the `web_api` and `profile` release gates.
pub fn profile_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/me/profile", get(profile::read))
}

pub(crate) mod namespaces;
mod profile;
