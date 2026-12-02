use axum::Router;
use axum::extract::FromRef;

use crate::AuthState;

pub fn routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#348): serve the account, session, sign-in and OAuth routes.
    Router::new()
}
