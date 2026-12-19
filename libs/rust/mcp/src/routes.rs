use axum::extract::{FromRef, Request, State};
use axum::http::header::{ACCEPT, CACHE_CONTROL, VARY};
use axum::http::{HeaderValue, Method, request::Parts};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get};
use axum::{Json, Router};

use crate::address::address_slug;
use crate::error::not_found_response;
use crate::{McpState, protected_resource, resource_method_not_allowed, serve, verify_call};

/// Serves each namespace's MCP address at `/{namespace}`; mount it under the MCP base.
pub fn transport_routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/{namespace}", any(handle))
}

/// Serves each namespace's OAuth protected-resource metadata at `/{namespace}`, without a credential; mount it under `/.well-known/oauth-protected-resource` and the MCP base's path.
pub fn metadata_routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route(
        "/{namespace}",
        get(metadata).fallback(resource_method_not_allowed),
    )
}

async fn handle(State(state): State<McpState>, request: Request) -> Response {
    let (mut parts, body) = request.into_parts();
    if asks_for_html(&parts) {
        return match address_slug(&mut parts).await {
            Some(slug) => {
                let page = Redirect::to(&format!("{}agents?namespace={slug}", state.web));
                ([(VARY, "Accept")], page).into_response()
            }
            None => not_found_response(),
        };
    }
    let caller = match verify_call(&state, &mut parts).await {
        Ok(caller) => caller,
        Err(response) => return response,
    };
    parts.extensions.insert(caller);
    let mut response = serve(&state, Request::from_parts(parts, body)).await;
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
    response
}

async fn metadata(State(state): State<McpState>, mut parts: Parts) -> Response {
    match address_slug(&mut parts).await {
        Some(slug) => Json(protected_resource(&state.library, &slug)).into_response(),
        None => not_found_response(),
    }
}

fn asks_for_html(parts: &Parts) -> bool {
    parts.method == Method::GET
        && parts
            .headers
            .get_all(ACCEPT)
            .iter()
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .filter_map(|range| range.split(';').next())
            .any(|range| range.trim().eq_ignore_ascii_case("text/html"))
}
