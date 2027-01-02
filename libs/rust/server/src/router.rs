use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use axum::extract::{FromRequestParts, MatchedPath, Path, Request, State};
use axum::http::header::{CACHE_CONTROL, ETAG};
use axum::http::request::Parts;
use axum::http::{HeaderValue, Method, StatusCode, Uri};
use axum::middleware::{Next, from_fn, from_fn_with_state, map_response};
use axum::response::{IntoResponse, Response};
use axum::routing::any;
use axum::{Extension, Router};
use lorebay_auth::{
    MCP_SURFACE, SecondStepRoute, WEB_API_SURFACE, confirm_email_change_route,
    email_change_state_route,
};
use lorebay_core::{
    FIGURES_SURFACE, HOME_SURFACE, LIVE_VIEW_SURFACE, MUTES_SURFACE, OVERVIEW_SURFACE,
    PINS_SURFACE, PREVIEWS_SURFACE, SEARCH_BY_KEY_SURFACE, SEARCH_BY_NAME_SURFACE,
    SEEN_STATE_SURFACE, STEP_UP_SURFACE, WriteOperation, decode_task_id,
};
use lorebay_http::{
    AdmissionCount, AgentWriteOutcome, AgentWriteOutcomeKind, Config, HttpSettings, ListenerKind,
    NOT_FOUND_GENERIC, ProblemResponse, WriteOutcomeTrace, admit_requests, apply_deadlines,
    apply_limits, apply_listener, apply_problems, count_open_answers, dispatch_write_outcome,
    is_observed_refusal, mark_route, observe_requests, omit_exit_codes, openapi_route,
    problem_code, scope_write_outcome, without_exit_codes,
};
use lorebay_jobs::ProcessRole;
use lorebay_messages::message;
use lorebay_problem::{ExitCodes, Problem};
use lorebay_renderer::PreviewKind;
use lorebay_types::Surface;
use lorebay_web_api::{WebApiState, file_routes};
use tower::{ServiceExt, service_fn};
use url::Url;
use uuid::Uuid;

use crate::bases::{base_authority, join, request_authority};
use crate::discovery::DISCOVERY_PATH;
use crate::release_gate::{
    gate, gate_any, gate_entry_comments, gate_feed, gate_method, gate_methods,
    gate_notification_settings, gate_other_session, gate_returned_failed, gate_trim,
};
use crate::signature::{apply_signature, apply_signed_limits};
use crate::skill::SKILL_PATH;
use crate::web_proxy::{WebProxy, public_web};
use crate::{AppState, HostRoute, Listener, MethodSurface, delivery, fallback, health};
use crate::{discovery, openapi, previews};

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
        http: (&Config, &HttpSettings),
        roles: &[ProcessRole],
    ) -> Self {
        let requests = AdmissionCount::new(http.1.requests_at_once, "capacity.requests_at_once");
        let public = public_routes(&state, host_routes.clone(), http, &requests);
        let answers = |router, kind| {
            count_open_answers(
                router,
                AdmissionCount::new(http.1.connections_at_once, "capacity.connections_at_once"),
                kind,
                http.0.trusted_proxies.clone().into(),
                http.1.ipv6_group,
            )
        };
        let internal = internal_routes(&state, host_routes);
        let trusted_proxies: Arc<[_]> = http.0.trusted_proxies.clone().into();
        Self {
            public: private_headers(problems(
                finish(
                    observe_requests(
                        answers(public, ListenerKind::Public),
                        ListenerKind::Public,
                        trusted_proxies.clone(),
                    ),
                    ready.clone(),
                ),
                &state,
            )),
            internal: private_headers(problems(
                finish(
                    observe_requests(
                        answers(
                            listener(
                                application(if roles.contains(&ProcessRole::Serve) {
                                    internal
                                } else {
                                    Router::new()
                                }),
                                ListenerKind::Internal,
                                http,
                                None,
                                Some(&requests),
                            ),
                            ListenerKind::Internal,
                        ),
                        ListenerKind::Internal,
                        trusted_proxies,
                    ),
                    ready,
                ),
                &state,
            )),
            render: render_routes(&state, http),
        }
    }
}

pub(crate) const NAMESPACES: &str = "/v1/namespaces";

fn render_source_routes(state: &AppState) -> Router<AppState> {
    let routes = gate(
        previews::version_render_routes(),
        state,
        PREVIEWS_SURFACE,
        None,
    );
    if state
        .library()
        .settings()
        .preview_kinds
        .contains(&PreviewKind::Office)
    {
        routes.merge(previews::store_render_routes())
    } else {
        routes
    }
}

/// Logical OSS route families; edits to OSS or health routes must update this list.
pub(crate) const OSS_ROUTES: &[&str] = &[
    "/openapi.json",
    DISCOVERY_PATH,
    SKILL_PATH,
    "/v1/openapi.json",
    NAMESPACES,
    "/v1/me/profile",
    "/v1/me/appearance",
    "/v1/me/account",
    "/v1/me/bot-checks",
    "/v1/me/notification-settings",
    "/v1/me/identities",
    "/v1/me/password",
    "/v1/me/recovery-links",
    "/v1/me/email-changes",
    "/v1/me/sessions",
    "/v1/me/sign-in-attempts",
    "/v1/me/cli-steps",
    "/v1/me/device-requests",
    "/v1/me/username",
    "/v1/me/sign-in-requests",
    "/v1/sign-in",
    "/oauth/authorize",
    "/oauth/token",
    "/oauth/device",
    "/sign-in/code",
    "/oauth/jwks",
    "/oauth/register",
    "/.well-known/oauth-authorization-server",
    "/mcp",
    "/.well-known/oauth-protected-resource/mcp",
    "/healthz",
    "/readyz",
    "/v1/me/setup-links",
    "/v1/server/accounts",
];

/// Reserved Core areas directly under a namespace; edits to Core routes must update this list.
pub(crate) const CORE_NAMESPACE_AREAS: &[&str] = &[
    "agents",
    "audit-events",
    "bulk-runs",
    "changes",
    "cli-sign-ins",
    "feed",
    "figures",
    "files",
    "goals",
    "home",
    "inbox",
    "join-prompt",
    "links",
    "mark-seen",
    "people",
    "preview-grants",
    "requests",
    "search",
    "session-start",
    "sign-ins",
    "since-you-looked",
    "spaces",
    "step-ups",
    "tasks",
    "tokens",
    "views",
];

fn public_routes(
    state: &AppState,
    host_routes: Vec<HostRoute>,
    http: (&Config, &HttpSettings),
    requests: &AdmissionCount,
) -> Router {
    let origins: Vec<_> = origin_routes(state, host_routes)
        .into_iter()
        .map(|(base, routes)| {
            let router = listener(
                application(routes.with_state(state.clone())),
                ListenerKind::Public,
                http,
                (base.origin() == state.bases.web.origin())
                    .then(|| state.web_proxy.clone())
                    .flatten(),
                Some(requests),
            );
            (base, router)
        })
        .collect();
    if origins.len() == 1 {
        return origins[0].1.clone();
    }
    let unknown = Router::new().fallback(|| async {
        ProblemResponse::from(
            Problem::builder()
                .code(NOT_FOUND_GENERIC)
                .detail(message!(lorebay_http, "not-found-generic"))
                .build(),
        )
    });
    Router::new().fallback_service(service_fn(move |request: Request| {
        let mut hosts = request.headers().get_all("host").iter();
        let authority = hosts
            .next()
            .filter(|_| hosts.next().is_none())
            .and_then(|host| host.to_str().ok())
            .and_then(request_authority);
        let mut matches = origins.iter().filter(|(base, _)| {
            authority.as_ref().is_some_and(|(host, port)| {
                base_authority(base).is_some_and(|(candidate, effective)| {
                    host == &candidate
                        && port.or_else(|| match base.scheme() {
                            "http" => Some(80),
                            "https" => Some(443),
                            _ => None,
                        }) == Some(effective)
                })
            })
        });
        let first = matches.next();
        let router = first
            .filter(|_| matches.next().is_none())
            .map_or_else(|| unknown.clone(), |(_, router)| router.clone());
        router.oneshot(request)
    }))
}

fn internal_routes(state: &AppState, host_routes: Vec<HostRoute>) -> Router {
    let (api, web) = branches(state, host_routes, Listener::Internal);
    let browser = internal_auth_routes(state)
        .merge(verified_internal_routes(
            state,
            WEB_API_SURFACE,
            gate(
                lorebay_web_api::seen_state_routes(),
                state,
                SEEN_STATE_SURFACE,
                Some(WEB_API_SURFACE),
            ),
        ))
        .merge(page_layout_routes(state))
        .merge(verified_internal_routes(
            state,
            WEB_API_SURFACE,
            lorebay_auth::appearance_routes(),
        ));
    let reference =
        Router::new().route("/openapi.json", openapi_route(state.documents.full.clone()));
    api.merge(web)
        // Only the web calls these, so no problem of theirs carries `exit_code`, a deadline's included.
        .merge(apply_deadlines(browser).layer(map_response(omit_exit_codes)))
        .merge(apply_deadlines(reference))
        .with_state(state.clone())
}

fn page_layout_routes(state: &AppState) -> Router<AppState> {
    verified_internal_routes(
        state,
        WEB_API_SURFACE,
        gate(
            lorebay_web_api::home_routes(),
            state,
            HOME_SURFACE,
            Some(WEB_API_SURFACE),
        ),
    )
    .merge(verified_internal_routes(
        state,
        WEB_API_SURFACE,
        gate(
            lorebay_web_api::space_layout_routes(),
            state,
            OVERVIEW_SURFACE,
            Some(WEB_API_SURFACE),
        ),
    ))
    .merge(verified_internal_routes(
        state,
        WEB_API_SURFACE,
        gate(
            lorebay_web_api::view_choice_routes(),
            state,
            LIVE_VIEW_SURFACE,
            Some(WEB_API_SURFACE),
        ),
    ))
}

fn origin_routes(state: &AppState, host_routes: Vec<HostRoute>) -> Vec<(Url, Router<AppState>)> {
    let (api, web) = branches(state, host_routes, Listener::Public);
    let protocol = [
        "/oauth/token",
        "/oauth/device",
        "/oauth/jwks",
        "/oauth/register",
    ]
    .into_iter()
    .fold(Router::new(), |routes, path| {
        routes.merge(endpoint(path, path, oauth(state), state))
    });
    let mut web = web;
    if state.bases.previews.is_none() {
        web = web.merge(previews::routes(state));
    }
    let bases = &state.bases;
    let mut origins: BTreeMap<String, (Url, Router<AppState>)> = BTreeMap::new();
    let mut branches = vec![
        (&bases.web, web),
        (&bases.api, api.merge(protocol)),
        (&bases.mcp, transport(state)),
    ];
    if let Some(base) = &bases.previews {
        branches.push((base, previews::routes(state)));
    }
    for (base, routes) in branches {
        let entry = origins
            .entry(base.origin().ascii_serialization())
            .or_insert_with(|| (base.clone(), Router::new()));
        let prefix = base.path().trim_end_matches('/');
        entry.1 = entry.1.clone().merge(if prefix.is_empty() {
            routes
        } else {
            Router::new().nest(prefix, routes)
        });
    }
    origins
        .into_values()
        .map(|(base, routes)| {
            let routes = origin_mirrors(&base, routes, state);
            (base, routes)
        })
        .collect()
}

fn origin_mirrors(base: &Url, routes: Router<AppState>, state: &AppState) -> Router<AppState> {
    let bases = &state.bases;
    if ![&bases.web, &bases.api, &bases.mcp]
        .iter()
        .any(|surface| surface.origin() == base.origin())
    {
        return routes;
    }
    let routes = routes.merge(metadata(state));
    if base.origin() == bases.api.origin() && bases.api.path() == "/" {
        routes
    } else {
        routes.nest("/v1", apply_deadlines(discovery::routes()))
    }
}

fn metadata(state: &AppState) -> Router<AppState> {
    endpoint(
        &format!(
            "/.well-known/oauth-authorization-server{}",
            state.bases.api.path().trim_end_matches('/')
        ),
        "/.well-known/oauth-authorization-server",
        oauth(state),
        state,
    )
    .merge(Router::new().nest(
        &format!(
            "/.well-known/oauth-protected-resource{}",
            state.bases.mcp.path().trim_end_matches('/')
        ),
        gate(lorebay_mcp::metadata_routes(), state, MCP_SURFACE, None),
    ))
}

fn branches(
    state: &AppState,
    host_routes: Vec<HostRoute>,
    listener: Listener,
) -> (Router<AppState>, Router<AppState>) {
    let mut api = Router::new().nest("/v1", v1_core_routes(state, listener));
    let mut web = Router::new();
    for route in host_routes.into_iter().filter(|route| {
        route.listener == listener
            || (listener == Listener::Internal
                && route.listener == Listener::Public
                && route.path.starts_with("/v1/")
                && route.signature.is_none())
    }) {
        let verifier = route.signature.is_none().then_some(WEB_API_SURFACE);
        let routes = if route.signature.is_some() {
            apply_signed_limits(route.router, route.limits.clone())
        } else {
            apply_limits(route.router, route.limits.clone())
        };
        let mounted = match listener {
            Listener::Internal => route.path.to_owned(),
            Listener::Public if route.path.starts_with("/v1/") => {
                join(&state.bases.api, route.path)
            }
            Listener::Public => join(&state.bases.web, route.path),
        };
        let routes = gate_methods(routes, state, &mounted, route.method_surfaces, verifier);
        let routes = match route.surface {
            Some(surface) => gate(routes, state, surface, verifier),
            None => routes,
        };
        let routes = match route.signature {
            Some(signature) => apply_signature(routes, signature, route.limits),
            None => routes,
        };
        // Outside the release gates, whose closed refusals verify the bearer too.
        let routes = if route.second_step {
            routes.layer(Extension(SecondStepRoute))
        } else {
            routes
        };
        if route.path.starts_with("/v1/") {
            api = api.nest(route.path, routes);
        } else {
            web = web.nest(route.path, routes);
        }
    }
    (api, web)
}

// Home is Internal-only.
const HOME_PATHS: [&str; 6] = [
    "/namespaces/{namespace}/home/layout",
    "/namespaces/{namespace}/home/layout/restore",
    "/namespaces/{namespace}/home/opens",
    "/namespaces/{namespace}/home/template",
    "/namespaces/{namespace}/home/pins",
    "/namespaces/{namespace}/home/suggestions/{suggestion}/hide",
];

// A space's layout is Internal-only.
const LAYOUT_PATHS: [&str; 4] = [
    "/namespaces/{namespace}/spaces/{space}/layout",
    "/namespaces/{namespace}/spaces/{space}/layout/restore",
    "/namespaces/{namespace}/spaces/{space}/setup-card/hide",
    "/namespaces/{namespace}/spaces/{space}/template",
];

// View choices are Internal-only.
const VIEW_PATHS: [&str; 1] = ["/namespaces/{namespace}/views/{view}"];

fn v1_core_routes(state: &AppState, listener: Listener) -> Router<AppState> {
    let documents = discovery::routes()
        .merge(gate(
            Router::new().route(
                "/openapi.json",
                openapi::reference(state.documents.public.clone()),
            ),
            state,
            Surface("api_reference"),
            None,
        ))
        .merge(gate_notification_settings(
            lorebay_notifications::settings_routes(),
            state,
        ));
    let mut v1 = web_api_routes(state, listener).merge(apply_deadlines(documents));
    if listener == Listener::Public {
        v1 = v1
            .route(
                "/namespaces/{namespace}/inbox/counts",
                any(fallback::not_found),
            )
            .route(
                "/namespaces/{namespace}/inbox/mark-read",
                any(fallback::not_found),
            )
            .route(
                "/namespaces/{namespace}/since-you-looked",
                any(fallback::not_found),
            )
            .route(
                "/namespaces/{namespace}/mark-seen",
                any(fallback::not_found),
            )
            .route(
                "/namespaces/{namespace}/spaces/{space}/mark-seen",
                any(fallback::not_found),
            );
        for path in HOME_PATHS.into_iter().chain(LAYOUT_PATHS).chain(VIEW_PATHS) {
            v1 = v1.route(path, any(fallback::not_found));
        }
    }
    v1
}

fn gate_mutes(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    gate(router, state, MUTES_SURFACE, Some(WEB_API_SURFACE))
}

fn web_api_routes(state: &AppState, listener: Listener) -> Router<AppState> {
    let mut bounded = lorebay_auth::routes()
        .merge(lorebay_web_api::routes(&state.request_sizes))
        .merge(gate_feed(lorebay_web_api::feed_routes(), state))
        .merge(gate_mutes(lorebay_web_api::mute_routes(), state))
        .merge(cli_step_routes(state))
        .merge(server_account_routes(state))
        .merge(search_routes(state))
        .merge(gate(
            gate_returned_failed(lorebay_web_api::figure_routes(), state),
            state,
            FIGURES_SURFACE,
            Some(WEB_API_SURFACE),
        ))
        .merge(gate(
            lorebay_auth::link_routes(),
            state,
            Surface("short_links"),
            Some(WEB_API_SURFACE),
        ))
        .merge(gate(
            lorebay_auth::step_up_routes(),
            state,
            STEP_UP_SURFACE,
            Some(WEB_API_SURFACE),
        ))
        .merge(space_page_api_routes(state))
        .merge(gate(
            lorebay_auth::profile_routes(),
            state,
            Surface("profile"),
            Some(WEB_API_SURFACE),
        ))
        .merge(gate(
            lorebay_audit::routes(state.audit_export),
            state,
            Surface("audit_log"),
            Some(WEB_API_SURFACE),
        ))
        .merge(gate(
            lorebay_notifications::routes(),
            state,
            Surface("inbox"),
            Some(WEB_API_SURFACE),
        ));
    // These set limits of their own, which the server's must not also bound.
    let mut own_limits =
        gate_trim(file_routes(state, &state.request_sizes), state).merge(gate_entry_comments(
            lorebay_web_api::knowledge_entry_routes(&state.request_sizes),
            state,
        ));
    if listener == Listener::Internal {
        bounded = bounded.merge(internal_web_api_routes(state));
        own_limits = own_limits.merge(live_api_routes(state));
    }
    bounded = bounded.merge(browser_session_routes(state, listener));
    let observe = from_fn_with_state(state.clone(), observe_web_api);
    let delivery = from_fn_with_state(state.clone(), delivery::attach_delivery);
    let bounded = bounded.layer(observe.clone()).layer(delivery.clone());
    let routes = apply_deadlines(bounded).merge(own_limits.layer(observe).layer(delivery));
    gate(routes, state, WEB_API_SURFACE, Some(WEB_API_SURFACE))
}

async fn observe_web_api(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let Some(observer) = state.write_outcome.as_ref() else {
        return next.run(request).await;
    };
    if !matches!(
        *request.method(),
        Method::POST | Method::PUT | Method::PATCH | Method::DELETE
    ) {
        return next.run(request).await;
    }
    let (mut parts, body) = request.into_parts();
    let params = Path::<Vec<(String, String)>>::from_request_parts(&mut parts, &())
        .await
        .map(|Path(values)| values)
        .unwrap_or_default();
    let operation = web_api_fallback_operation(&parts);
    let target_id = web_api_seed_target(operation, &params);
    let initial = WriteOutcomeTrace::builder()
        .operation(operation.map(WriteOperation::as_str))
        .target_id(target_id)
        .build();
    let request = Request::from_parts(parts, body);
    let (response, trace) = scope_write_outcome(initial, next.run(request)).await;
    if let Some(outcome) = build_web_api_outcome(&state, &response, trace) {
        dispatch_write_outcome(Some(observer), outcome);
    }
    response
}

fn web_api_fallback_operation(parts: &Parts) -> Option<WriteOperation> {
    let template = parts.extensions.get::<MatchedPath>()?.as_str();
    let normalized = template
        .find("/v1/")
        .map_or(template, |index| &template[index..]);
    lorebay_auth::write_operation_for_route(&parts.method, normalized).or_else(|| {
        lorebay_web_api::write_operation_for_route(&parts.method, normalized, &parts.uri)
    })
}

fn web_api_seed_target(
    operation: Option<WriteOperation>,
    params: &[(String, String)],
) -> Option<Uuid> {
    let value = |name: &str| {
        params
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, v)| v.as_str())
    };
    if operation.is_some_and(WriteOperation::targets_space) {
        return value("space").and_then(|raw| Uuid::parse_str(raw).ok());
    }
    if let Some(task) = value("task") {
        return decode_task_id(task);
    }
    for name in ["goal", "request", "suggestion", "proposal", "file"] {
        if let Some(raw) = value(name) {
            return Uuid::parse_str(raw).ok();
        }
    }
    if let Some(rest) = value("rest") {
        let entry = rest.trim_start_matches('/').split('/').next();
        if let Some(id) = entry.and_then(|raw| Uuid::parse_str(raw).ok()) {
            return Some(id);
        }
    }
    None
}

fn build_web_api_outcome(
    state: &AppState,
    response: &Response,
    trace: WriteOutcomeTrace,
) -> Option<AgentWriteOutcome> {
    if trace.bulk {
        return None;
    }
    let (Some(tenant_id), Some(agent_sign_in_id), Some(operation)) =
        (trace.tenant_id, trace.agent_sign_in_id, trace.operation)
    else {
        return None;
    };
    let status = response.status();
    let outcome = if status.is_success() {
        AgentWriteOutcomeKind::Succeeded
    } else {
        let code = problem_code(response)?;
        if !is_observed_refusal(status.as_u16(), code) {
            return None;
        }
        AgentWriteOutcomeKind::Refused {
            code: code.to_owned(),
        }
    };
    Some(
        AgentWriteOutcome::builder()
            .tenant_id(tenant_id)
            .agent_sign_in_id(agent_sign_in_id)
            .agent_id(trace.agent_id)
            .vendor_code(trace.vendor_code)
            .operation(operation)
            .target_id(trace.target_id)
            .outcome(outcome)
            .occurred_at(state.library().clock_time())
            .replayed(trace.replayed)
            .build(),
    )
}

fn internal_web_api_routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .merge(gate(
            lorebay_web_api::preview_routes(),
            state,
            PREVIEWS_SURFACE,
            Some(WEB_API_SURFACE),
        ))
        .merge(gate(
            lorebay_notifications::inbox_routes(),
            state,
            Surface("inbox"),
            Some(WEB_API_SURFACE),
        ))
}

fn live_api_routes(state: &AppState) -> Router<AppState> {
    gate(
        lorebay_live::routes(),
        state,
        Surface("live"),
        Some(WEB_API_SURFACE),
    )
    .merge(gate(
        lorebay_live::viewer_routes(),
        state,
        Surface("presence"),
        Some(WEB_API_SURFACE),
    ))
}

fn search_routes(state: &AppState) -> Router<AppState> {
    gate_any(
        lorebay_web_api::search_routes(),
        state,
        &[SEARCH_BY_KEY_SURFACE, SEARCH_BY_NAME_SURFACE],
        SEARCH_BY_NAME_SURFACE,
        Some(WEB_API_SURFACE),
    )
}

fn cli_step_routes(state: &AppState) -> Router<AppState> {
    gate(
        lorebay_auth::cli_step_routes(),
        state,
        Surface("cli_sign_in"),
        Some(WEB_API_SURFACE),
    )
}

fn server_account_routes(state: &AppState) -> Router<AppState> {
    gate(
        lorebay_auth::server_account_routes(),
        state,
        Surface("server_settings"),
        Some(WEB_API_SURFACE),
    )
}

fn space_page_api_routes(state: &AppState) -> Router<AppState> {
    gate(
        lorebay_web_api::comment_routes(&state.request_sizes),
        state,
        Surface("comments"),
        Some(WEB_API_SURFACE),
    )
    .merge(gate(
        lorebay_web_api::pin_routes(),
        state,
        PINS_SURFACE,
        Some(WEB_API_SURFACE),
    ))
}

fn endpoint(
    path: &str,
    target: &'static str,
    routes: Router<AppState>,
    state: &AppState,
) -> Router<AppState> {
    let service: Router = routes.with_state(state.clone());
    Router::new().route_service(
        path,
        service_fn(move |mut request: Request| {
            let service = service.clone();
            async move {
                let path = request
                    .uri()
                    .query()
                    .map_or_else(|| target.to_owned(), |query| format!("{target}?{query}"));
                match Uri::builder().path_and_query(path).build() {
                    Ok(uri) => {
                        *request.uri_mut() = uri;
                        service.oneshot(request).await
                    }
                    Err(_) => Ok(StatusCode::BAD_REQUEST.into_response()),
                }
            }
        }),
    )
}

fn oauth(state: &AppState) -> Router<AppState> {
    gate(
        lorebay_auth::oauth_routes(state),
        state,
        Surface("oauth"),
        None,
    )
}
fn transport(state: &AppState) -> Router<AppState> {
    apply_deadlines(
        gate(
            lorebay_http::apply_body_limit(
                lorebay_mcp::transport_routes(),
                state.request_sizes.mcp,
            ),
            state,
            MCP_SURFACE,
            Some(MCP_SURFACE),
        )
        .merge(lorebay_mcp::slug_routes()),
    )
}

fn private_headers(router: Router) -> Router {
    router.layer(from_fn(private_route_headers))
}

async fn private_route_headers(request: Request, next: Next) -> Response {
    let path = request.uri().path();
    let mut segments = path.rsplit('/');
    let seen_state = match (segments.next(), segments.nth(1)) {
        (Some("mark-seen" | "since-you-looked"), Some("namespaces")) => {
            segments.next() == Some("v1")
        }
        (Some("mark-seen"), Some("spaces")) => {
            segments.nth(1) == Some("namespaces") && segments.next() == Some("v1")
        }
        _ => false,
    };
    let home = path.starts_with("/v1/namespaces/") && path.split('/').nth(4) == Some("home");
    let views = path.starts_with("/v1/namespaces/") && path.split('/').nth(4) == Some("views");
    let layout = path.starts_with("/v1/namespaces/")
        && matches!(path.split('/').nth(4), Some("spaces"))
        && matches!(
            path.split('/').nth(6),
            Some("layout" | "setup-card" | "template")
        );
    let preview = path
        .split('/')
        .collect::<Vec<_>>()
        .windows(3)
        .any(|segments| {
            matches!(
                segments,
                ["versions", _, "preview"] | ["namespaces", _, "preview-grants"]
            )
        });
    let private = preview
        || seen_state
        || home
        || views
        || layout
        || path == "/v1/me/appearance"
        || path.split('/').any(|segment| segment == "personal-context");
    let mut response = next.run(request).await;
    if private {
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("private, no-store"));
        response.headers_mut().remove(ETAG);
    }
    response
}

fn listener(
    router: Router,
    kind: ListenerKind,
    http: (&Config, &HttpSettings),
    proxy: Option<WebProxy>,
    requests: Option<&AdmissionCount>,
) -> Router {
    let router = apply_listener(router, kind, http.0.trusted_proxies.clone());
    let router = match requests {
        Some(count) => admit_requests(
            router,
            count.clone(),
            kind,
            http.0.trusted_proxies.clone().into(),
            http.1.ipv6_group,
        ),
        None => router,
    };
    mark_route(public_web(router, proxy))
}

fn problems(router: Router, state: &AppState) -> Router {
    apply_problems(router, state.problem_settings(ExitCodes::Include))
}

fn application(router: Router) -> Router {
    router
        .fallback(fallback::not_found)
        .method_not_allowed_fallback(fallback::method_not_allowed)
}

fn finish(router: Router, ready: Arc<AtomicBool>) -> Router {
    router.merge(health::routes(ready).method_not_allowed_fallback(fallback::method_not_allowed))
}

fn internal_auth_routes(state: &AppState) -> Router<AppState> {
    bot_check_routes(state)
        .route(
            "/v1/me/account",
            lorebay_auth::create_account_route().merge(gate_method(
                lorebay_auth::delete_account_route(),
                state,
                Surface("account_deletion"),
                Some(WEB_API_SURFACE),
            )),
        )
        .route(
            "/v1/me/sessions",
            gate_method(
                lorebay_auth::create_session_route(),
                state,
                Surface("sign_in"),
                None,
            ),
        )
        .route("/v1/me/password", lorebay_auth::password_route())
        .route("/v1/me/recovery-links", lorebay_auth::recovery_link_route())
        .route(
            "/v1/me/recovery-links/state",
            lorebay_auth::recovery_link_state_route(),
        )
        .route("/v1/me/email-changes/state", email_change_state_route())
        .route("/v1/me/email-changes/confirm", confirm_email_change_route())
        .route(
            "/v1/me/account/confirmation-links",
            lorebay_auth::confirmation_link_route(),
        )
        .merge(Router::new().nest(
            "/v1",
            without_exit_codes(gate(
                lorebay_auth::session_routes(),
                state,
                Surface("sign_in"),
                None,
            )),
        ))
        .merge(internal_verified_auth_routes(state))
}

fn internal_verified_auth_routes(state: &AppState) -> Router<AppState> {
    Router::new()
        .merge(verified_internal_routes(
            state,
            Surface("sign_in"),
            lorebay_auth::setup_link_routes(state),
        ))
        .merge(verified_internal_routes(
            state,
            Surface("cli_sign_in"),
            lorebay_auth::cli_sign_in_routes(),
        ))
        .merge(verified_internal_routes(
            state,
            Surface("oauth"),
            lorebay_auth::consent_request_routes(),
        ))
        .route(
            "/v1/namespaces/{namespace}/sign-ins",
            gate_method(
                lorebay_auth::consent_decision_route(),
                state,
                Surface("oauth"),
                Some(WEB_API_SURFACE),
            ),
        )
}

fn verified_internal_routes(
    state: &AppState,
    surface: Surface,
    routes: Router<AppState>,
) -> Router<AppState> {
    Router::new().nest(
        "/v1",
        without_exit_codes(gate(routes, state, surface, Some(WEB_API_SURFACE))),
    )
}

fn bot_check_routes(state: &AppState) -> Router<AppState> {
    without_exit_codes(gate_any(
        Router::new().route("/v1/me/bot-checks", lorebay_auth::bot_check_route()),
        state,
        &[Surface("sign_in"), Surface("sign_up"), Surface("recovery")],
        Surface("sign_in"),
        None,
    ))
}

fn browser_session_routes(state: &AppState, listener: Listener) -> Router<AppState> {
    let session_list = lorebay_auth::list_sessions_route();
    let routes = if listener == Listener::Internal {
        Router::new().route(
            "/me/sessions",
            gate_method(
                session_list,
                state,
                Surface("sign_in_security"),
                Some(WEB_API_SURFACE),
            ),
        )
    } else {
        Router::new()
            .merge(gate(
                Router::new().route("/me/sessions", session_list),
                state,
                Surface("sign_in_security"),
                Some(WEB_API_SURFACE),
            ))
            .merge(gate(
                Router::new().route("/me/account", lorebay_auth::delete_account_route()),
                state,
                Surface("account_deletion"),
                Some(WEB_API_SURFACE),
            ))
    };
    routes
        .merge(identity_routes(state, listener))
        .merge(gate(
            Router::new().route(
                "/me/sessions/current",
                lorebay_auth::delete_current_session_route(),
            ),
            state,
            Surface("sign_in"),
            Some(WEB_API_SURFACE),
        ))
        .merge(gate(
            gate_other_session(
                Router::new().route(
                    "/me/sessions/{session}",
                    lorebay_auth::delete_session_route(),
                ),
                state,
            ),
            state,
            Surface("sign_in"),
            Some(WEB_API_SURFACE),
        ))
}

fn identity_routes(state: &AppState, listener: Listener) -> Router<AppState> {
    let mounted = match listener {
        Listener::Internal => "/v1/me/identities".to_owned(),
        Listener::Public => join(&state.bases.api, "/v1/me/identities"),
    };
    let routes = Router::new()
        .route(
            "/me/identities",
            lorebay_auth::list_identities_route().merge(lorebay_auth::add_identity_route()),
        )
        .route(
            "/me/identities/{identity}",
            lorebay_auth::remove_identity_route(),
        );
    gate_methods(
        routes,
        state,
        &mounted,
        vec![
            MethodSurface::builder()
                .method(Method::GET)
                .path("")
                .surface(Surface("sign_in_security"))
                .build(),
            MethodSurface::builder()
                .method(Method::POST)
                .path("")
                .surface(Surface("sign_in_security"))
                .build(),
            MethodSurface::builder()
                .method(Method::POST)
                .path("")
                .surface(Surface("social_sign_in"))
                .build(),
            MethodSurface::builder()
                .method(Method::DELETE)
                .path("/{identity}")
                .surface(Surface("sign_in_security"))
                .build(),
        ],
        Some(WEB_API_SURFACE),
    )
}

fn render_routes(state: &AppState, http: (&Config, &HttpSettings)) -> Router {
    problems(
        observe_requests(
            listener(
                application(
                    without_exit_codes(render_source_routes(state)).with_state(state.clone()),
                ),
                ListenerKind::Render,
                http,
                None,
                None,
            ),
            ListenerKind::Render,
            http.0.trusted_proxies.clone().into(),
        ),
        state,
    )
}
