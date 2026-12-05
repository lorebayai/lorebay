use axum::Router;
use axum::extract::{FromRef, Request, State};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, get};

use crate::{
    MCP_PATH, McpState, authenticated, metadata_path, protected_resource,
    resource_method_not_allowed,
};

pub fn routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    transport_routes().merge(metadata_routes())
}

/// Serves MCP calls without mounting OAuth protected-resource metadata.
pub fn transport_routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route(MCP_PATH, any(handle))
}

/// Serves unauthenticated OAuth protected-resource metadata without mounting MCP calls.
pub fn metadata_routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route(
        &metadata_path(MCP_PATH),
        get(metadata).fallback(resource_method_not_allowed),
    )
}

async fn handle(State(state): State<McpState>, request: Request) -> Response {
    authenticated(&state.library, request, async |request| {
        state.transport.handle(request).await.into_response()
    })
    .await
}

async fn metadata(State(state): State<McpState>) -> impl IntoResponse {
    protected_resource(State(state.library)).await
}
