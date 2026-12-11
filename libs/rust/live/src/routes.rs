use axum::Router;
use axum::extract::FromRef;

use crate::LiveState;

pub fn routes<S>() -> Router<S>
where
    LiveState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#596): serve watch_changes through Hub::open and LiveStream::into_sse.
    Router::new()
}
