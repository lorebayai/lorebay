use std::time::Duration;

use axum::Router;
use axum::extract::{FromRef, Request, State};
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, post};
use error::OAuthError;
use lorebay_http::{JSON_MEDIA_TYPE, RouteLimits, apply_limits};
use typed_builder::TypedBuilder;

use crate::domain::{
    AUTHORIZATION_CODE_GRANT, CODE_RESPONSE_TYPE, DEVICE_AUTHORIZATION_PATH, JWKS_PATH,
    PUBLIC_CLIENT_AUTH_METHOD, REGISTRATION_PATH, TOKEN_PATH,
};
use crate::{AuthState, Settings};

pub use error::no_store_headers;

pub fn oauth_routes<S>(state: &S) -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    let quick = AuthState::from_ref(state).settings.quick_request_timeout;
    let token = post_route(
        quick,
        TOKEN_PATH,
        post(token::token),
        FORM_MEDIA_TYPE,
        OAuthError::InvalidTokenRequest,
    );
    let device = post_route(
        quick,
        DEVICE_AUTHORIZATION_PATH,
        post(device::request),
        FORM_MEDIA_TYPE,
        OAuthError::InvalidDeviceRequest,
    );
    let registration = post_route(
        quick,
        REGISTRATION_PATH,
        post(register::register),
        JSON_MEDIA_TYPE,
        OAuthError::InvalidRequest,
    );
    Router::new()
        .merge(token)
        .merge(device)
        .merge(registration)
        .route(
            AUTHORIZATION_METADATA_PATH,
            get(metadata::authorization_server).fallback(method_not_allowed),
        )
        .route(JWKS_PATH, get(jwks::jwks).fallback(method_not_allowed))
}

mod device;
mod error;
mod jwks;
mod metadata;
mod register;
mod token;

const AUTHORIZATION_METADATA_PATH: &str = "/.well-known/oauth-authorization-server";
const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const REFRESH_TOKEN_GRANT: &str = "refresh_token";
const RUN_CODE_GRANT: &str = "urn:lorebay:params:oauth:grant-type:run-code";
const PKCE_METHOD: &str = "S256";
const FORM_MEDIA_TYPE: &str = "application/x-www-form-urlencoded";
const OAUTH_BODY_LIMIT: usize = 64_000;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RegistrationLimits {
    client_name_max_bytes: usize,
    redirect_uri_limit: usize,
    redirect_uri_max_bytes: usize,
}

impl From<&Settings> for RegistrationLimits {
    fn from(settings: &Settings) -> Self {
        Self::builder()
            .client_name_max_bytes(settings.registration_client_name_max_bytes)
            .redirect_uri_limit(settings.registration_redirect_uri_limit)
            .redirect_uri_max_bytes(settings.registration_redirect_uri_max_bytes)
            .build()
    }
}

fn post_route<S: Clone + Send + Sync + 'static>(
    timeout: Duration,
    path: &str,
    route: MethodRouter<S>,
    media_type: &'static str,
    refusal: fn(StatusCode) -> OAuthError,
) -> Router<S> {
    apply_limits(
        Router::new().route(path, route.fallback(method_not_allowed)),
        RouteLimits::builder()
            .body_limit(OAUTH_BODY_LIMIT)
            .timeout(timeout)
            .media_types(vec![media_type])
            .build(),
    )
    .layer(from_fn_with_state(refusal, answer_as_oauth))
}

async fn answer_as_oauth(
    State(refusal): State<fn(StatusCode) -> OAuthError>,
    request: Request,
    next: Next,
) -> Response {
    let mut response = next.run(request).await;
    let status = response.status();
    if matches!(
        status,
        StatusCode::PAYLOAD_TOO_LARGE | StatusCode::UNSUPPORTED_MEDIA_TYPE
    ) {
        // A new response: `apply_problems` would render the limit's problem extension over the body.
        return refusal(status).into_response();
    }
    let headers = response.headers_mut();
    for (name, value) in no_store_headers() {
        headers.insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn method_not_allowed() -> OAuthError {
    OAuthError::MethodNotAllowed
}
