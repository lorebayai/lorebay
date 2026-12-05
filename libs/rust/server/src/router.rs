use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use axum::Router;
use lorebay_web_api::file_routes;

use crate::previews;
use crate::{AppState, HostRoute, Listener, fallback, health};

pub(crate) struct Routers {
    pub public: Router,
    pub internal: Router,
    pub render: Router,
}

impl Routers {
    pub fn new(state: AppState, host_routes: Vec<HostRoute>, ready: Arc<AtomicBool>) -> Self {
        Self {
            public: finish(router(state.clone(), host_routes), ready.clone()),
            internal: finish(oss_routes().with_state(state.clone()), ready),
            render: previews::render_routes()
                .with_state(state)
                .fallback(fallback::not_found)
                .method_not_allowed_fallback(fallback::method_not_allowed),
        }
    }
}

/// Every path OSS mounts; edits to oss_routes() or health::routes() must update this list.
pub(crate) const OSS_ROUTES: &[&str] = &[
    "/api/v1/agents",
    "/api/v1/users",
    "/api/v1/device-sign-in-request",
    "/api/v1/device-sign-in-decision",
    "/api/v1/authorization-request",
    "/api/v1/authorization-decision",
    "/api/v1/sign-in",
    "/api/v1/spaces",
    "/oauth/authorize",
    "/oauth/token",
    "/oauth/device",
    "/oauth/device/verify",
    "/oauth/register",
    "/.well-known/oauth-authorization-server",
    "/mcp",
    "/.well-known/oauth-protected-resource/mcp",
    "/files/{location}",
    "/healthz",
    "/readyz",
];

pub(crate) fn router(state: AppState, host_routes: Vec<HostRoute>) -> Router {
    host_routes
        .into_iter()
        // TODO(#347): serve `WebHost` routes on the web-host listener.
        .filter(|route| route.listener == Listener::Public)
        .fold(oss_routes(), |router, route| {
            router.nest(route.path, route.router)
        })
        .with_state(state)
}

fn oss_routes() -> Router<AppState> {
    Router::new()
        .nest(
            API_PREFIX,
            lorebay_auth::routes().merge(lorebay_web_api::routes()),
        )
        .merge(lorebay_auth::oauth_routes())
        .merge(file_routes())
        .merge(lorebay_mcp::routes())
        .merge(lorebay_live::routes())
        .merge(lorebay_notifications::routes())
        .merge(previews::routes())
}

fn finish(router: Router, ready: Arc<AtomicBool>) -> Router {
    router
        .merge(health::routes(ready))
        .fallback(fallback::not_found)
        .method_not_allowed_fallback(fallback::method_not_allowed)
}

const API_PREFIX: &str = "/api/v1";
