use axum::Router;
use axum::extract::FromRef;

use crate::ApiState;

pub fn routes<S>() -> Router<S>
where
    ApiState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#349): serve the core Web API.
    Router::new()
}
