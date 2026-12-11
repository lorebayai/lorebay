use axum::extract::{Request, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_http::ListenerKind;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::people::OutcomeResponse;
use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::person_sign_in::{self, RefreshListener, Tokens};
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, read_json, require_non_empty};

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

pub(crate) async fn refresh(
    State(state): State<AuthState>,
    listener: Option<Extension<ListenerKind>>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let request: RefreshRequest = read_json(request, &state).await?;
    require_non_empty("refresh_token", request.refresh_token.expose())?;
    let listener = match listener {
        Some(Extension(ListenerKind::Internal)) => RefreshListener::Internal,
        _ => RefreshListener::External,
    };
    let tokens = person_sign_in::refresh(
        &state,
        &state.database,
        request.refresh_token.expose(),
        listener,
    )
    .await?;
    Ok((no_store_headers(), Json(TokenResponse::from(tokens))).into_response())
}

pub(crate) async fn log_out(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
) -> Result<Json<OutcomeResponse>, AuthProblem> {
    person_sign_in::log_out(&state, &state.database, caller).await?;
    Ok(Json(OutcomeResponse::builder().outcome("done").build()))
}
