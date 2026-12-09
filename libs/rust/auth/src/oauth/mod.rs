use axum::Router;
use axum::extract::{DefaultBodyLimit, FromRef, State};
use axum::response::Response;
use axum::routing::{get, post};
use error::OAuthError;
use typed_builder::TypedBuilder;

use crate::domain::{
    AUTHORIZATION_PATH, DEVICE_AUTHORIZATION_PATH, DEVICE_VERIFICATION_PATH, JWKS_PATH,
    REGISTRATION_PATH, TOKEN_PATH,
};
use crate::{AuthState, Config};

pub use error::no_store_headers;

pub fn oauth_routes<S>() -> Router<S>
where
    AuthState: FromRef<S>,
    S: Clone + Send + Sync + 'static,
{
    Router::new()
        .route(
            AUTHORIZATION_PATH,
            get(authorization_page).fallback(method_not_allowed),
        )
        .route(TOKEN_PATH, post(token::token).fallback(method_not_allowed))
        .route(
            DEVICE_AUTHORIZATION_PATH,
            post(device::request).fallback(method_not_allowed),
        )
        .route(
            DEVICE_VERIFICATION_PATH,
            get(device_page).fallback(method_not_allowed),
        )
        .route(
            AUTHORIZATION_METADATA_PATH,
            get(metadata::authorization_server).fallback(method_not_allowed),
        )
        .route(JWKS_PATH, get(jwks::jwks).fallback(method_not_allowed))
        .route(
            REGISTRATION_PATH,
            post(register::register)
                .fallback(method_not_allowed)
                .layer(DefaultBodyLimit::disable()),
        )
}

mod device;
mod error;
mod jwks;
mod metadata;
mod register;
mod token;

const AUTHORIZATION_METADATA_PATH: &str = "/.well-known/oauth-authorization-server";
const DEVICE_CODE_GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";
const AUTHORIZATION_CODE_GRANT: &str = "authorization_code";
const REFRESH_TOKEN_GRANT: &str = "refresh_token";
const CODE_RESPONSE_TYPE: &str = "code";
const PUBLIC_CLIENT_AUTH_METHOD: &str = "none";
const PKCE_METHOD: &str = "S256";

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RegistrationLimits {
    client_name_max_bytes: usize,
    redirect_uri_limit: usize,
    redirect_uri_max_bytes: usize,
}

impl From<&Config> for RegistrationLimits {
    fn from(config: &Config) -> Self {
        Self::builder()
            .client_name_max_bytes(config.registration_client_name_max_bytes)
            .redirect_uri_limit(config.registration_redirect_uri_limit)
            .redirect_uri_max_bytes(config.registration_redirect_uri_max_bytes)
            .build()
    }
}

async fn authorization_page(State(state): State<AuthState>) -> Response {
    state.consent_pages.authorization()
}

async fn device_page(State(state): State<AuthState>) -> Response {
    state.consent_pages.device()
}

async fn method_not_allowed() -> OAuthError {
    OAuthError::MethodNotAllowed
}
