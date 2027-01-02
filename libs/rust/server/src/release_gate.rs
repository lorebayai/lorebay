use std::sync::Arc;

use axum::Router;
use axum::extract::{FromRef, FromRequestParts, MatchedPath, RawPathParams, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::http::{Extensions, HeaderMap, Method};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::MethodRouter;
use lorebay_auth::{AuthState, MCP_SURFACE, WEB_API_SURFACE, verify_web_api_bearer};
use lorebay_core::{
    ACTIVITY_SURFACE, COMMENTS_SURFACE, CallerError, FEED_SURFACE, RETURNED_FAILED_SURFACE,
    TRIM_SURFACE, entry_comment_address,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{ProblemResponse, feature_unsupported, record_server_error};
use lorebay_mcp::McpState;
use lorebay_types::{Released, Surface};
use lorebay_web_api::WebApiError;
use typed_builder::TypedBuilder;
use url::form_urlencoded;

use crate::{AppState, MethodSurface, fallback};

pub(crate) fn gate(
    router: Router<AppState>,
    state: &AppState,
    surface: Surface,
    verifier: Option<Surface>,
) -> Router<AppState> {
    if Released::from_ref(state).contains(surface) {
        return router;
    }
    closed(router, state, surface, verifier)
}

fn closed(
    router: Router<AppState>,
    state: &AppState,
    surface: Surface,
    verifier: Option<Surface>,
) -> Router<AppState> {
    let settings = (state.clone(), surface, verifier);
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(from_fn_with_state(settings, check))
}

pub(crate) fn gate_any(
    router: Router<AppState>,
    state: &AppState,
    surfaces: &[Surface],
    fallback: Surface,
    verifier: Option<Surface>,
) -> Router<AppState> {
    let released = Released::from_ref(state);
    if surfaces.iter().any(|&surface| released.contains(surface)) {
        return router;
    }
    gate(router, state, fallback, verifier)
}

pub(crate) fn gate_method(
    router: MethodRouter<AppState>,
    state: &AppState,
    surface: Surface,
    verifier: Option<Surface>,
) -> MethodRouter<AppState> {
    if Released::from_ref(state).contains(surface) {
        return router;
    }
    router.layer(from_fn_with_state(
        (state.clone(), surface, verifier),
        check,
    ))
}

pub(crate) fn gate_feed(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    let released = Released::from_ref(state);
    if released.contains(FEED_SURFACE) {
        return router;
    }
    router.layer(from_fn_with_state(state.clone(), check_feed))
}

async fn check_feed(State(state): State<AppState>, request: Request, next: Next) -> Response {
    let activity = request.uri().query().is_some_and(|query| {
        form_urlencoded::parse(query.as_bytes()).any(|(name, _)| name == "space")
    });
    let surface = if activity {
        ACTIVITY_SURFACE
    } else {
        FEED_SURFACE
    };
    if Released::from_ref(&state).contains(surface) {
        return next.run(request).await;
    }
    check(
        State((state, surface, Some(WEB_API_SURFACE))),
        request,
        next,
    )
    .await
}

pub(crate) fn gate_trim(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    if Released::from_ref(state).contains(TRIM_SURFACE) {
        return router;
    }
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(from_fn_with_state(state.clone(), check_trim))
}

async fn check_trim(State(state): State<AppState>, request: Request, next: Next) -> Response {
    if request
        .extensions()
        .get::<MatchedPath>()
        .is_some_and(|path| {
            path.as_str().ends_with("/files/versions")
                || path.as_str().ends_with("/files/versions/trim")
        })
    {
        return check(
            State((state, TRIM_SURFACE, Some(WEB_API_SURFACE))),
            request,
            next,
        )
        .await;
    }
    next.run(request).await
}

pub(crate) fn gate_entry_comments(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    if Released::from_ref(state).contains(COMMENTS_SURFACE) {
        return router;
    }
    router.layer(from_fn_with_state(state.clone(), check_entry_comments))
}

pub(crate) fn gate_returned_failed(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    if Released::from_ref(state).contains(RETURNED_FAILED_SURFACE) {
        return router;
    }
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(from_fn_with_state(state.clone(), check_returned_failed))
}

async fn check_returned_failed(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    if request
        .extensions()
        .get::<MatchedPath>()
        .is_some_and(|path| {
            let path = path.as_str();
            path.ends_with("/figures/returned-failed") || path.ends_with("/tasks/outcomes")
        })
    {
        return check(
            State((state, RETURNED_FAILED_SURFACE, Some(WEB_API_SURFACE))),
            request,
            next,
        )
        .await;
    }
    next.run(request).await
}

async fn check_entry_comments(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let (mut parts, body) = request.into_parts();
    let matched = RawPathParams::from_request_parts(&mut parts, &())
        .await
        .is_ok_and(|params| {
            params
                .iter()
                .any(|(name, value)| name == "rest" && entry_comment_address(value).is_some())
        });
    let request = Request::from_parts(parts, body);
    if matched {
        return check(
            State((state, COMMENTS_SURFACE, Some(WEB_API_SURFACE))),
            request,
            next,
        )
        .await;
    }
    next.run(request).await
}

pub(crate) fn gate_methods(
    router: Router<AppState>,
    state: &AppState,
    mounted: &str,
    surfaces: Vec<MethodSurface>,
    verifier: Option<Surface>,
) -> Router<AppState> {
    let released = Released::from_ref(state);
    let closed: Arc<[ClosedMethod]> = surfaces
        .into_iter()
        .filter(|gated| !released.contains(gated.surface))
        .map(|gated| {
            let path = gated.path.trim_matches('/');
            let matched = if path.is_empty() {
                mounted.into()
            } else {
                format!("{mounted}/{path}").into()
            };
            ClosedMethod {
                matched,
                method: gated.method,
                surface: gated.surface,
            }
        })
        .collect();
    if closed.is_empty() {
        return router;
    }
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(from_fn_with_state(
            (state.clone(), closed, verifier),
            check_method,
        ))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ClosedMethod {
    method: Method,
    matched: Box<str>,
    surface: Surface,
}

async fn check_method(
    State((state, closed, verifier)): State<(AppState, Arc<[ClosedMethod]>, Option<Surface>)>,
    request: Request,
    next: Next,
) -> Response {
    let surface = request
        .extensions()
        .get::<MatchedPath>()
        .and_then(|matched| {
            let matched = matched.as_str().trim_end_matches('/');
            let method = request.method();
            closed.iter().find_map(|gated| {
                (gated.matched.as_ref() == matched
                    && (gated.method == *method
                        || (gated.method == Method::GET && *method == Method::HEAD)))
                    .then_some(gated.surface)
            })
        });
    match surface {
        Some(surface) => check(State((state, surface, verifier)), request, next).await,
        None => next.run(request).await,
    }
}

async fn check(
    State((state, surface, verifier)): State<(AppState, Surface, Option<Surface>)>,
    request: Request,
    _next: Next,
) -> Response {
    let bearer = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"));
    if bearer && let Some(verifier) = verifier {
        let refused = if verifier == MCP_SURFACE {
            let (mut parts, _) = request.into_parts();
            lorebay_mcp::verify_call(&McpState::from_ref(&state), &mut parts)
                .await
                .err()
        } else {
            web_api_refusal(&state, request.headers(), request.extensions()).await
        };
        if let Some(response) = refused {
            return response;
        }
    }
    ProblemResponse::from(feature_unsupported(surface.0)).into_response()
}

async fn web_api_refusal(
    state: &AppState,
    headers: &HeaderMap,
    extensions: &Extensions,
) -> Option<Response> {
    let auth = AuthState::from_ref(state);
    let error = match verify_web_api_bearer(&auth, headers, extensions).await {
        Ok(Some(_)) => return None,
        Ok(None) => return Some(WebApiError::Unauthorized.into_response()),
        Err(error) => error,
    };
    Some(verification_refusal(error))
}

fn verification_refusal(error: anyhow::Error) -> Response {
    let error = match error.downcast::<CallerError>() {
        Ok(
            caller_error @ (CallerError::AccountDeleted
            | CallerError::AccountStopped
            | CallerError::CliConfirmationReplaced { .. }
            | CallerError::CliSignInEnded { .. }
            | CallerError::FreshSignInRequired { .. }
            | CallerError::SecondStepRequired
            | CallerError::SessionEnded
            | CallerError::TokenExpired { .. }
            | CallerError::TokenRevoked { .. }
            | CallerError::TokenStopped { .. }
            | CallerError::TokenWaiting { .. }
            | CallerError::TokenHeld { .. }
            | CallerError::TokensOff
            | CallerError::AgentSignInEnded { .. }
            | CallerError::AgentSponsorDeparted(_)),
        ) => return WebApiError::from(caller_error).into_response(),
        Ok(other) => anyhow::Error::from(other),
        Err(error) => error,
    };
    let refusal = if is_database_timeout(error.as_ref()) {
        tracing::warn!(%error, "release gate caller resolution timed out");
        WebApiError::Timeout
    } else {
        record_server_error("release gate caller resolution", error);
        WebApiError::Internal
    };
    refusal.into_response()
}

pub(crate) fn gate_notification_settings(
    router: Router<AppState>,
    state: &AppState,
) -> Router<AppState> {
    let released = Released::from_ref(state);
    if released.contains(WEB_API_SURFACE)
        && released.contains(Surface("notifications"))
        && released.contains(Surface("unsubscribe"))
    {
        return router;
    }
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(from_fn_with_state(
            state.clone(),
            check_notification_settings,
        ))
}

async fn check_notification_settings(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let released = Released::from_ref(&state);
    let has_auth = request.headers().contains_key(AUTHORIZATION);
    if has_auth
        && let Some(response) =
            web_api_refusal(&state, request.headers(), request.extensions()).await
    {
        return response;
    }
    let surface = if *request.method() == Method::PATCH && !has_auth {
        Surface("unsubscribe")
    } else {
        Surface("notifications")
    };
    if !released.contains(WEB_API_SURFACE) {
        return ProblemResponse::from(feature_unsupported(WEB_API_SURFACE.0)).into_response();
    }
    if !released.contains(surface) {
        return ProblemResponse::from(feature_unsupported(surface.0)).into_response();
    }
    next.run(request).await
}

pub(crate) fn gate_other_session(router: Router<AppState>, state: &AppState) -> Router<AppState> {
    if Released::from_ref(state).contains(Surface("sign_in_security")) {
        return router;
    }
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(from_fn_with_state(state.clone(), check_other_session))
}

async fn check_other_session(
    State(state): State<AppState>,
    request: Request,
    next: Next,
) -> Response {
    let bearer = request
        .headers()
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split_once(' '))
        .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"));
    if bearer {
        let auth = AuthState::from_ref(&state);
        let verified =
            match verify_web_api_bearer(&auth, request.headers(), request.extensions()).await {
                Ok(Some(verified)) => verified,
                Ok(None) => return WebApiError::Unauthorized.into_response(),
                Err(error) => return verification_refusal(error),
            };
        let own = request
            .uri()
            .path()
            .rsplit('/')
            .next()
            .is_some_and(|id| id == verified.session);
        if request.method() == Method::DELETE
            && own
            && !matches!(
                verified.method.as_str(),
                "cli_sign_in" | "agent_sign_in" | "personal_token"
            )
        {
            return next.run(request).await;
        }
    }
    ProblemResponse::from(feature_unsupported("sign_in_security")).into_response()
}
