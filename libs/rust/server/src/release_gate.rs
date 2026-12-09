use axum::Router;
use axum::extract::{FromRef, Request, State};
use axum::http::header::AUTHORIZATION;
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use lorebay_auth::MCP_SURFACE;
use lorebay_core::CallerError;
use lorebay_database::is_database_timeout;
use lorebay_http::{ProblemResponse, feature_unsupported};
use lorebay_types::{Released, Surface};
use lorebay_web_api::{WebApiError, WebApiState};

use crate::{AppState, fallback};

pub(crate) fn gate(
    router: Router<AppState>,
    state: &AppState,
    surface: Surface,
    verifier: Option<Surface>,
) -> Router<AppState> {
    if Released::from_ref(state).contains(surface) {
        return router;
    }
    let settings = (state.clone(), surface, verifier);
    router
        .method_not_allowed_fallback(fallback::method_not_allowed)
        .layer(from_fn_with_state(settings, check))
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
        let result = if verifier == MCP_SURFACE {
            state
                .library()
                .resolve_caller(request.headers(), request.extensions())
                .await
        } else {
            state
                .caller_resolver()
                .resolve(request.headers(), request.extensions())
                .await
        };
        match result {
            Ok(Some(_)) => {}
            Ok(None) => {
                return if verifier == MCP_SURFACE {
                    lorebay_mcp::challenge(state.library())
                } else {
                    WebApiError::Unauthorized.into_response()
                };
            }
            Err(error) => {
                let error = match error.downcast::<CallerError>() {
                    Ok(CallerError::AccountDeleted) => {
                        return if verifier == MCP_SURFACE {
                            lorebay_mcp::account_deleted(state.library())
                        } else {
                            WebApiError::from(CallerError::AccountDeleted).into_response()
                        };
                    }
                    Ok(
                        caller_error @ (CallerError::CliSignInEnded { .. }
                        | CallerError::SessionEnded),
                    ) => {
                        return WebApiError::from(caller_error).into_response();
                    }
                    Ok(other) => anyhow::Error::from(other),
                    Err(error) => error,
                };
                tracing::error!(%error, "release gate caller resolution failed");
                return if is_database_timeout(error.as_ref()) {
                    WebApiError::Timeout
                } else {
                    WebApiError::Internal
                }
                .into_response();
            }
        }
    }
    ProblemResponse::from(feature_unsupported(surface.0)).into_response()
}
