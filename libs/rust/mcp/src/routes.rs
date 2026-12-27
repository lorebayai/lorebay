use axum::extract::{FromRef, Request, State};
use axum::http::header::{ACCEPT, CACHE_CONTROL, VARY};
use axum::http::{HeaderValue, Method, request::Parts};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{any, get};
use axum::{Json, Router};
use lorebay_core::TaskPluginOfferHint;

use crate::address::{address_slug, address_target};
use crate::error::not_found_response;
use crate::{McpState, protected_resource, resource_method_not_allowed, serve, verify_call};

/// Serves each namespace's MCP address at `/{namespace}/{id}`; mount it under the MCP base.
pub fn transport_routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/{namespace}/{id}", any(handle))
}

/// Redirects a browser's GET on `/{namespace}` to My agents, and answers 404 to everything else.
pub fn slug_routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route("/{namespace}", any(handle_slug))
}

/// Serves each namespace's OAuth protected-resource metadata at `/{namespace}/{id}`, without a credential; mount it under `/.well-known/oauth-protected-resource` and the MCP base's path.
pub fn metadata_routes<S>() -> Router<S>
where
    McpState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new().route(
        "/{namespace}/{id}",
        get(metadata).fallback(resource_method_not_allowed),
    )
}

async fn handle(State(state): State<McpState>, request: Request) -> Response {
    let (mut parts, body) = request.into_parts();
    if asks_for_html(&parts) {
        return match address_target(&mut parts).await {
            Some(target) => redirect_agents(state.web.as_str(), &target.id),
            None => not_found_response(),
        };
    }
    parts.extensions.insert(TaskPluginOfferHint::default());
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

async fn handle_slug(State(state): State<McpState>, request: Request) -> Response {
    let (mut parts, _body) = request.into_parts();
    if asks_for_html(&parts) {
        return match address_slug(&mut parts).await {
            Some(slug) => redirect_agents(state.web.as_str(), &slug),
            None => not_found_response(),
        };
    }
    not_found_response()
}

async fn metadata(State(state): State<McpState>, mut parts: Parts) -> Response {
    match address_target(&mut parts).await {
        Some(target) => Json(protected_resource(&state.library, &target)).into_response(),
        None => not_found_response(),
    }
}

fn redirect_agents(web: &str, namespace: &str) -> Response {
    let page = Redirect::to(&format!("{web}agents?namespace={namespace}"));
    ([(VARY, "Accept")], page).into_response()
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
