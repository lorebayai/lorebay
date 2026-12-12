use std::net::{Ipv4Addr, Ipv6Addr};

use axum::Json;
use axum::extract::rejection::JsonRejection;
use axum::extract::{DefaultBodyLimit, FromRef, FromRequest, FromRequestParts, Request, State};
use axum::http::{StatusCode, request::Parts};
use axum::response::{IntoResponse, Response};
use lorebay_http::ClientIp;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use url::{Host, Url};

use crate::AuthState;
use crate::domain::{self, NewOAuthClient};
use crate::oauth::error::{OAuthError, no_store_headers};
use crate::oauth::{
    AUTHORIZATION_CODE_GRANT, CODE_RESPONSE_TYPE, PUBLIC_CLIENT_AUTH_METHOD, REFRESH_TOKEN_GRANT,
    RegistrationLimits,
};
use crate::rate_limit::{REGISTRATION_PREFIX, check_rate_limit};

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RegistrationRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    application_type: Option<String>,
    client_name: String,
    #[serde(default = "default_grant_types")]
    grant_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    posts: Option<bool>,
    redirect_uris: Vec<String>,
    #[serde(default = "default_response_types")]
    response_types: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    software_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    software_statement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[builder(default = None)]
    software_version: Option<String>,
    token_endpoint_auth_method: String,
}

pub(super) struct RegistrationAttempt;

impl<S> FromRequestParts<S> for RegistrationAttempt
where
    AuthState: FromRef<S>,
    S: Send + Sync,
{
    type Rejection = OAuthError;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let state = AuthState::from_ref(state);
        let address = parts
            .extensions
            .get::<ClientIp>()
            .ok_or(OAuthError::Internal)?;
        check_rate_limit(
            state.identity.rate_limits.as_ref(),
            &state
                .identity
                .address_limit_key(REGISTRATION_PREFIX, address.0),
            &state.identity.registration_window,
        )
        .await?;
        Ok(Self)
    }
}

impl TryFrom<&RegistrationRequest> for NewOAuthClient {
    type Error = OAuthError;

    fn try_from(request: &RegistrationRequest) -> Result<Self, Self::Error> {
        let metadata = serde_json::to_string(request).map_err(|error| {
            tracing::error!(%error, "could not encode OAuth client metadata");
            OAuthError::Internal
        })?;
        Ok(Self::builder()
            .client_name(request.client_name.clone())
            .metadata(metadata)
            .build())
    }
}

impl RegistrationRequest {
    fn validate(&self, limits: &RegistrationLimits) -> Result<(), OAuthError> {
        if self.client_name.len() > limits.client_name_max_bytes
            || self.redirect_uris.len() > limits.redirect_uri_limit
        {
            return Err(OAuthError::InvalidClientMetadata);
        }
        if self.redirect_uris.is_empty()
            || self
                .redirect_uris
                .iter()
                .any(|uri| uri.len() > limits.redirect_uri_max_bytes || !valid_redirect_uri(uri))
        {
            return Err(OAuthError::InvalidRedirectUri);
        }
        if self.token_endpoint_auth_method != PUBLIC_CLIENT_AUTH_METHOD
            || self.client_name.trim().is_empty()
            || self
                .software_id
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            || self
                .software_version
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            || self
                .software_statement
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            || self
                .application_type
                .as_deref()
                .is_some_and(|value| !matches!(value, "native" | "web"))
            || self.response_types != [CODE_RESPONSE_TYPE]
            || !self
                .grant_types
                .iter()
                .any(|grant| grant == AUTHORIZATION_CODE_GRANT)
            || self.grant_types.iter().any(|grant| {
                !matches!(
                    grant.as_str(),
                    AUTHORIZATION_CODE_GRANT | REFRESH_TOKEN_GRANT
                )
            })
        {
            return Err(OAuthError::InvalidClientMetadata);
        }
        Ok(())
    }
}

pub(super) async fn register(
    State(state): State<AuthState>,
    _attempt: RegistrationAttempt,
    mut request: Request,
) -> Result<Response, OAuthError> {
    DefaultBodyLimit::max(state.config.registration_body_limit_bytes).apply(&mut request);
    let Json(metadata) = Json::<RegistrationRequest>::from_request(request, &state)
        .await
        .map_err(json_error)?;
    metadata.validate(&RegistrationLimits::from(&state.config))?;
    let input = NewOAuthClient::try_from(&metadata)?;
    let client_id = domain::register_client(&state.database, input, state.clock.as_ref()).await?;
    let body = RegistrationResponse::builder()
        .client_id(client_id)
        .metadata(metadata)
        .build();
    Ok((StatusCode::CREATED, no_store_headers(), Json(body)).into_response())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RegistrationResponse {
    client_id: String,
    #[serde(flatten)]
    metadata: RegistrationRequest,
}

fn valid_redirect_uri(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    let loopback = match url.host() {
        Some(Host::Domain("localhost")) => true,
        Some(Host::Ipv4(address)) => address == Ipv4Addr::LOCALHOST,
        Some(Host::Ipv6(address)) => address == Ipv6Addr::LOCALHOST,
        _ => false,
    };
    (url.scheme() == "https" || url.scheme() == "http" && loopback)
        && url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && value.trim() == value
}

fn json_error(error: JsonRejection) -> OAuthError {
    let status = match error.status() {
        StatusCode::PAYLOAD_TOO_LARGE => StatusCode::PAYLOAD_TOO_LARGE,
        StatusCode::UNSUPPORTED_MEDIA_TYPE => StatusCode::UNSUPPORTED_MEDIA_TYPE,
        _ => StatusCode::BAD_REQUEST,
    };
    OAuthError::InvalidRequest(status)
}

fn default_grant_types() -> Vec<String> {
    vec![AUTHORIZATION_CODE_GRANT.to_owned()]
}

fn default_response_types() -> Vec<String> {
    vec![CODE_RESPONSE_TYPE.to_owned()]
}
