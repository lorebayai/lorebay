use axum::Router;
use axum::extract::FromRef;

use crate::McpState;

pub fn routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    // TODO(#351): serve MCP at each namespace's address.
    Router::new()
}
