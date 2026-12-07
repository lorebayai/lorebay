use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use axum::Router;
use lorebay_auth::{MCP_SURFACE, WEB_API_SURFACE};
use lorebay_http::{
    Config, ListenerKind, ProblemSettings, apply_limits, apply_listener, apply_problems,
};
use lorebay_problem::ExitCodes;
use lorebay_types::Surface;
use lorebay_web_api::{WebApiState, file_routes};

use crate::previews;
use crate::release_gate::gate;
use crate::web_proxy::public_web;
use crate::{AppState, HostRoute, Listener, fallback, health};

pub(crate) struct Routers {
    pub public: Router,
    pub internal: Router,
    pub render: Router,
}

impl Routers {
    pub fn new(
        state: AppState,
        host_routes: Vec<HostRoute>,
        ready: Arc<AtomicBool>,
        http: &Config,
    ) -> Self {
        let serve = |kind, routes| listener(application(routes), &state, kind, http);
        Self {
            public: finish(
                serve(
                    ListenerKind::Public,
                    router(state.clone(), host_routes.clone(), Listener::Public),
                ),
                ready.clone(),
            ),
            internal: finish(
                serve(
                    ListenerKind::Internal,
                    router(state.clone(), host_routes, Listener::Internal),
                ),
                ready,
            ),
            render: serve(
                ListenerKind::Render,
                gate(previews::render_routes(), &state, Surface("previews"), None)
                    .with_state(state.clone()),
            ),
        }
    }
}

/// Logical OSS route families; edits to OSS or health routes must update this list.
pub(crate) const OSS_ROUTES: &[&str] = &[
    "/v1/agents",
    "/v1/users",
    "/v1/device-sign-in-request",
    "/v1/device-sign-in-decision",
    "/v1/authorization-request",
    "/v1/authorization-decision",
    "/v1/sign-in",
    "/v1/spaces",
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

fn router(state: AppState, host_routes: Vec<HostRoute>, listener: Listener) -> Router {
    let mut api = api_routes(&state);
    let mut router = oss_routes(&state);
    for route in host_routes
        .into_iter()
        .filter(|route| route.listener == listener)
    {
        let routes = apply_limits(route.router, route.limits);
        let routes = match route.surface {
            Some(surface) => gate(routes, &state, surface, Some(WEB_API_SURFACE)),
            None => routes,
        };
        if route.path.starts_with("/v1/") {
            api = api.nest(route.path, routes);
        } else {
            router = router.nest(route.path, routes);
        }
    }
    match listener {
        Listener::Public => router.nest("/api", api),
        Listener::Internal => router.merge(api),
    }
    .with_state(state)
}

fn api_routes(state: &AppState) -> Router<AppState> {
    Router::new().nest(
        API_PREFIX,
        gate(
            lorebay_auth::routes().merge(lorebay_web_api::routes()),
            state,
            WEB_API_SURFACE,
            Some(WEB_API_SURFACE),
        )
        .merge(lorebay_live::routes())
        .merge(lorebay_notifications::routes()),
    )
}

fn oss_routes(state: &AppState) -> Router<AppState> {
    let gated = |routes, surface, caller| gate(routes, state, surface, caller);
    Router::new()
        .merge(gated(
            lorebay_auth::oauth_routes().merge(lorebay_mcp::metadata_routes()),
            Surface("oauth"),
            None,
        ))
        .merge(file_routes())
        .merge(gated(
            lorebay_mcp::transport_routes(),
            MCP_SURFACE,
            Some(MCP_SURFACE),
        ))
        .merge(gated(previews::routes(), Surface("previews"), None))
}

fn listener(router: Router, state: &AppState, kind: ListenerKind, http: &Config) -> Router {
    let host = state.library().settings().server_name.clone();
    let router = apply_listener(router, kind, http.trusted_proxies.clone());
    let router = match kind {
        ListenerKind::Public => public_web(router, state.web_proxy.clone()),
        _ => router,
    };
    apply_problems(
        router,
        ProblemSettings::builder()
            .exit_codes(ExitCodes::Include)
            .host(host)
            .build(),
    )
}

fn application(router: Router) -> Router {
    router
        .fallback(fallback::not_found)
        .method_not_allowed_fallback(fallback::method_not_allowed)
}

fn finish(router: Router, ready: Arc<AtomicBool>) -> Router {
    router.merge(health::routes(ready).method_not_allowed_fallback(fallback::method_not_allowed))
}

const API_PREFIX: &str = "/v1";
