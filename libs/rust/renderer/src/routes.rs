use axum::Router;
use axum::extract::FromRef;

use crate::RendererState;

pub fn routes<S>() -> Router<S>
where
    RendererState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#355): serve the preview route.
    Router::new()
}
