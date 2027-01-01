use std::time::Duration;

use axum::Router;
use axum::extract::{FromRef, Request, State};
use axum::http::header::CONNECTION;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{MethodRouter, get, post};
pub(crate) use error::OAuthError;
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
    let settings = &AuthState::from_ref(state).settings;
    let quick = settings.quick_request_timeout;
    let registration_body = RegistrationLimits::from(settings).body_limit();
    let token = post_route(
        TOKEN_PATH,
        post(token::token),
        route_limits(quick, FORM_MEDIA_TYPE, None),
        OAuthError::InvalidTokenRequest,
    );
    let device = post_route(
        DEVICE_AUTHORIZATION_PATH,
        post(device::request).delete(device::cancel),
        route_limits(quick, FORM_MEDIA_TYPE, None),
        OAuthError::InvalidDeviceRequest,
    );
    let registration = post_route(
        REGISTRATION_PATH,
        post(register::register),
        route_limits(quick, JSON_MEDIA_TYPE, Some(registration_body)),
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
// JSON may write each byte as a six-byte `\u` escape.
const JSON_ESCAPE_BYTES: usize = 6;
// Room for the registration fields no setting bounds.
const REGISTRATION_OTHER_BYTES: usize = 13 * 1024;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RegistrationLimits {
    client_name_max_bytes: usize,
    redirect_uri_limit: usize,
    redirect_uri_max_bytes: usize,
}

impl RegistrationLimits {
    /// The largest body whose named fields are all within these limits.
    fn body_limit(&self) -> usize {
        let uris = self.redirect_uri_limit * self.redirect_uri_max_bytes;
        JSON_ESCAPE_BYTES * (self.client_name_max_bytes + uris) + REGISTRATION_OTHER_BYTES
    }
}

impl From<&Settings> for RegistrationLimits {
    fn from(settings: &Settings) -> Self {
        Self::builder()
            .client_name_max_bytes(settings.registration.name_length)
            .redirect_uri_limit(settings.registration.redirect_uris)
            .redirect_uri_max_bytes(settings.registration.redirect_uri_length)
            .build()
    }
}

/// A `body_limit` of none takes the server's `body.limit`.
fn route_limits(
    timeout: Duration,
    media_type: &'static str,
    body_limit: Option<usize>,
) -> RouteLimits {
    RouteLimits::builder()
        .body_limit(body_limit)
        .timeout(timeout)
        .media_types(vec![media_type])
        .build()
}

fn post_route<S: Clone + Send + Sync + 'static>(
    path: &str,
    route: MethodRouter<S>,
    limits: RouteLimits,
    refusal: fn(StatusCode) -> OAuthError,
) -> Router<S> {
    let router = Router::new().route(path, route.fallback(method_not_allowed));
    apply_limits(router, limits).layer(from_fn_with_state(refusal, answer_as_oauth))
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
        let connection = response.headers().get(CONNECTION).cloned();
        let mut response = refusal(status).into_response();
        if let Some(connection) = connection {
            response.headers_mut().insert(CONNECTION, connection);
        }
        return response;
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
