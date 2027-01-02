use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Form, Json};
use lorebay_core::Tenant;
use lorebay_http::RequestId;
use lorebay_types::{Bases, Secret};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::error::{OAuthError, no_store_headers};
use super::{AUTHORIZATION_CODE_GRANT, REFRESH_TOKEN_GRANT, RUN_CODE_GRANT};
use crate::AuthState;
use crate::domain::oauth_token::{
    CodeExchange, RunCodeExchange, TokenGrant, TokenRefresh, grant_tokens,
};
use crate::domain::person_sign_in::Tokens;
use crate::domain::resource::resource_target;
use crate::domain::{authorization_server_metadata, names_document};
use crate::telemetry::{AuthFlow, record_oauth_result};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TokenRequest {
    grant_type: String,
    client_id: String,
    code: Option<Secret<String>>,
    redirect_uri: Option<String>,
    code_verifier: Option<Secret<String>>,
    refresh_token: Option<Secret<String>>,
    resource: Option<String>,
    device_code: Option<Secret<String>>,
    client_secret: Option<Secret<String>>,
    client_assertion: Option<Secret<String>>,
}

impl TokenRequest {
    // Nothing checks a credential, so one from a document app is refused rather than passed unread.
    fn refuse_credentials(&self, headers: &HeaderMap) -> Result<(), OAuthError> {
        if !names_document(&self.client_id) {
            return Ok(());
        }
        if headers.contains_key(header::AUTHORIZATION) {
            return Err(OAuthError::InvalidClient(StatusCode::UNAUTHORIZED));
        }
        if self.client_secret.is_some() || self.client_assertion.is_some() {
            return Err(OAuthError::InvalidClient(StatusCode::BAD_REQUEST));
        }
        Ok(())
    }

    fn validate(self, bases: &Bases) -> Result<TokenGrant, OAuthError> {
        let target_tenant = match self.resource.as_deref() {
            None => None,
            Some(resource) if resource == authorization_server_metadata(bases).issuer => None,
            Some(resource) => Some(
                resource_target(bases, resource)
                    .ok_or(OAuthError::InvalidTarget)?
                    .id,
            ),
        };
        let client_id = required(Some(self.client_id))?;
        match self.grant_type.as_str() {
            AUTHORIZATION_CODE_GRANT => {
                let code_verifier = required_secret(self.code_verifier)?;
                if !(43..=128).contains(&code_verifier.expose().len())
                    || !code_verifier.expose().bytes().all(|byte| {
                        byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
                    })
                {
                    return Err(OAuthError::InvalidTokenRequest(StatusCode::BAD_REQUEST));
                }
                Ok(TokenGrant::AuthorizationCode(
                    CodeExchange::builder()
                        .client_id(client_id)
                        .code(required_secret(self.code)?)
                        .redirect_uri(required(self.redirect_uri)?)
                        .code_verifier(code_verifier)
                        .target_tenant(target_tenant)
                        .build(),
                ))
            }
            super::DEVICE_CODE_GRANT => Ok(TokenGrant::DeviceCode {
                client_id,
                device_code: required_secret(self.device_code)?,
                target_tenant,
            }),
            REFRESH_TOKEN_GRANT => Ok(TokenGrant::RefreshToken(
                TokenRefresh::builder()
                    .client_id(client_id)
                    .refresh_token(required_secret(self.refresh_token)?)
                    .target_tenant(target_tenant)
                    .build(),
            )),
            RUN_CODE_GRANT => Ok(TokenGrant::RunCode(
                RunCodeExchange::builder()
                    .client_id(client_id)
                    .code(required_secret(self.code)?)
                    .target_tenant(target_tenant)
                    .build(),
            )),
            "" => Err(OAuthError::InvalidTokenRequest(StatusCode::BAD_REQUEST)),
            _ => Err(OAuthError::UnsupportedGrantType),
        }
    }
}

pub(super) async fn token(
    State(state): State<AuthState>,
    request_id: Option<Extension<RequestId>>,
    headers: HeaderMap,
    body: Result<Form<TokenRequest>, FormRejection>,
) -> Result<Response, OAuthError> {
    let Form(request) =
        body.map_err(|_| OAuthError::InvalidTokenRequest(StatusCode::BAD_REQUEST))?;
    let flow = if request.grant_type == super::DEVICE_CODE_GRANT {
        AuthFlow::DeviceCode
    } else {
        AuthFlow::OAuthToken
    };
    let result = exchange_tokens(&state, &headers, request).await;
    record_oauth_result(flow, &result, request_id.as_ref().map(|Extension(id)| id));
    result
}

async fn exchange_tokens(
    state: &AuthState,
    headers: &HeaderMap,
    request: TokenRequest,
) -> Result<Response, OAuthError> {
    request.refuse_credentials(headers)?;
    let grant = request.validate(&state.bases)?;
    let tokens = grant_tokens(state, &state.database, grant).await?;
    Ok((no_store_headers(), Json(TokenResponse::from(tokens))).into_response())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TokenResponse {
    access_token: Secret<String>,
    refresh_token: Secret<String>,
    token_type: &'static str,
    expires_in: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    namespace: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    namespace_id: Option<String>,
}

impl From<(Tokens, Option<Tenant>)> for TokenResponse {
    fn from((tokens, tenant): (Tokens, Option<Tenant>)) -> Self {
        let (namespace, namespace_id) = tenant.map(|tenant| (tenant.slug, tenant.id)).unzip();
        Self::builder()
            .access_token(tokens.access_token)
            .refresh_token(tokens.refresh_token)
            .namespace(namespace)
            .namespace_id(namespace_id)
            .token_type("Bearer")
            .expires_in(tokens.expires_in)
            .build()
    }
}

fn required(value: Option<String>) -> Result<String, OAuthError> {
    value
        .filter(|value| !value.is_empty())
        .ok_or(OAuthError::InvalidTokenRequest(StatusCode::BAD_REQUEST))
}

fn required_secret(value: Option<Secret<String>>) -> Result<Secret<String>, OAuthError> {
    value
        .filter(|value| !value.expose().is_empty())
        .ok_or(OAuthError::InvalidTokenRequest(StatusCode::BAD_REQUEST))
}
