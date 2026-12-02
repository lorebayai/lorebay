use axum::Router;
use axum::extract::FromRef;

use crate::LiveState;

pub fn routes<S>() -> Router<S>
where
    LiveState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#345): serve the live stream.
    Router::new()
}
