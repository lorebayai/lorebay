use std::net::SocketAddr;

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_http::Envelope;
use lorebay_problem::FieldError;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::person_sign_in::{self, Tokens};
use crate::error::{AuthError, invalid_json};
use crate::oauth::no_store_headers;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct LoginRequest {
    username: String,
    password: Secret<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub(crate) struct RefreshRequest {
    refresh_token: Secret<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct TokenResponse {
    access_token: Secret<String>,
    refresh_token: Secret<String>,
    token_type: &'static str,
    expires_in: u64,
}

impl From<Tokens> for TokenResponse {
    fn from(tokens: Tokens) -> Self {
        Self::builder()
            .access_token(tokens.access_token)
            .refresh_token(tokens.refresh_token)
            .token_type("Bearer")
            .expires_in(tokens.expires_in)
            .build()
    }
}

impl LoginRequest {
    fn validate(&self) -> Result<(), AuthError> {
        validate_field("username", &self.username)?;
        validate_field("password", self.password.expose())
    }
}

pub(crate) async fn log_in(
    State(state): State<AuthState>,
    Extension(peer): Extension<SocketAddr>,
    request: Result<Json<LoginRequest>, JsonRejection>,
) -> Result<Response, AuthError> {
    let Json(request) = request.map_err(invalid_json)?;
    request.validate()?;
    let tokens = person_sign_in::log_in(
        &state.identity,
        &state.database,
        peer.ip(),
        request.username,
        request.password,
    )
    .await?;
    Ok((
        no_store_headers(),
        Envelope::<TokenResponse>::builder().data(tokens).build(),
    )
        .into_response())
}

pub(crate) async fn refresh(
    State(state): State<AuthState>,
    request: Result<Json<RefreshRequest>, JsonRejection>,
) -> Result<Response, AuthError> {
    let Json(request) = request.map_err(invalid_json)?;
    validate_field("refresh_token", request.refresh_token.expose())?;
    let tokens = person_sign_in::refresh(
        &state.identity,
        &state.database,
        request.refresh_token.expose(),
    )
    .await?;
    Ok((
        no_store_headers(),
        Envelope::<TokenResponse>::builder().data(tokens).build(),
    )
        .into_response())
}

pub(crate) async fn log_out(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
) -> Result<Envelope<()>, AuthError> {
    person_sign_in::log_out(&state.database, caller).await?;
    Ok(Envelope::builder().data(()).build())
}

fn validate_field(field: &str, value: &str) -> Result<(), AuthError> {
    if value.is_empty() {
        return Err(AuthError::InvalidBody(vec![
            FieldError::builder()
                .field(field)
                .code("required")
                .message("Must not be empty.")
                .build(),
        ]));
    }
    Ok(())
}
