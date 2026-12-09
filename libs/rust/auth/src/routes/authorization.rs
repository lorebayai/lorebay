use axum::Json;
use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::response::{IntoResponse, Response};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use lorebay_http::Envelope;
use lorebay_problem::FieldError;
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use url::Url;

use crate::AuthState;
use crate::domain::authorization::{
    self, AgentNameConflict, AuthorizationDecision, AuthorizationDetails, AuthorizationError,
    AuthorizationInput, CLI_CLIENT_ID,
};
use crate::domain::caller::VerifiedCaller;
use crate::error::{AuthError, invalid_json};
use crate::oauth::no_store_headers;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct AuthorizationRequest {
    client_id: String,
    redirect_uri: String,
    response_type: String,
    code_challenge: Option<String>,
    code_challenge_method: Option<String>,
    state: Option<String>,
    resource: Option<String>,
}

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DecisionRequest {
    #[serde(flatten)]
    authorization: AuthorizationRequest,
    decision: Decision,
    agent_name: Option<String>,
    #[serde(default)]
    replace_existing: bool,
}

impl AuthorizationRequest {
    fn validate(self) -> Result<AuthorizationInput, AuthError> {
        if self.client_id.is_empty() {
            return Err(invalid_parameter("client_id"));
        }
        if self.client_id == CLI_CLIENT_ID {
            return Err(AuthError::InvalidBody(vec![
                FieldError::builder()
                    .field("client_id")
                    .code("unauthorized_client")
                    .message("This client signs in with a device code.")
                    .build(),
            ]));
        }
        if Url::parse(&self.redirect_uri).is_err() || self.redirect_uri.trim() != self.redirect_uri
        {
            return Err(invalid_parameter("redirect_uri"));
        }
        if self.response_type != "code" {
            return Err(invalid_parameter("response_type"));
        }
        let challenge = self
            .code_challenge
            .ok_or_else(|| invalid_parameter("code_challenge"))?;
        if URL_SAFE_NO_PAD
            .decode(&challenge)
            .map_or(true, |bytes| bytes.len() != 32)
        {
            return Err(invalid_parameter("code_challenge"));
        }
        if self.code_challenge_method.as_deref() != Some("S256") {
            return Err(invalid_parameter("code_challenge_method"));
        }
        Ok(AuthorizationInput::builder()
            .client_id(self.client_id)
            .redirect_uri(self.redirect_uri)
            .code_challenge(challenge)
            .state(self.state)
            .resource(self.resource)
            .build())
    }
}

impl From<AuthorizationError> for AuthError {
    fn from(error: AuthorizationError) -> Self {
        match error {
            AuthorizationError::AccountDeleted => Self::AccountDeleted,
            AuthorizationError::Tenant(error) => error.into(),
            AuthorizationError::Unauthorized => Self::Unauthorized,
            AuthorizationError::Caller(error) => error.into(),
            AuthorizationError::AgentNameTaken => Self::InvalidBody(vec![
                FieldError::builder()
                    .field("agent_name")
                    .code("taken")
                    .message("You already have an agent with this name.")
                    .build(),
            ]),
            AuthorizationError::AgentNameTooLong => Self::InvalidBody(vec![
                FieldError::builder()
                    .field("agent_name")
                    .code("too_long")
                    .message(error.to_string())
                    .build(),
            ]),
            AuthorizationError::InvalidParameter(field) => invalid_parameter(field),
            AuthorizationError::InvalidTarget => Self::InvalidBody(vec![
                FieldError::builder()
                    .field("resource")
                    .code("invalid_target")
                    .message("The resource must name a namespace MCP address.")
                    .build(),
            ]),
            error => Self::internal(&error, "authorization operation failed"),
        }
    }
}

pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    body: Result<Json<AuthorizationRequest>, JsonRejection>,
) -> Result<Response, AuthError> {
    let Json(request) = body.map_err(invalid_json)?;
    let input = request.validate()?;
    let details = authorization::read_authorization_request(&state, &caller, &input).await?;
    let body = Envelope::<AuthorizationResponse>::builder()
        .data(details)
        .build();
    Ok((no_store_headers(), body).into_response())
}

pub(crate) async fn decide(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    body: Result<Json<DecisionRequest>, JsonRejection>,
) -> Result<Response, AuthError> {
    let Json(request) = body.map_err(invalid_json)?;
    let input = request.authorization.validate()?;
    let decision = match request.decision {
        Decision::Approve => AuthorizationDecision::Approve {
            agent_name: request.agent_name,
            conflict: if request.replace_existing {
                AgentNameConflict::Replace
            } else {
                AgentNameConflict::Reject
            },
        },
        Decision::Decline => AuthorizationDecision::Decline,
    };
    let redirect = authorization::decide_authorization(&state, &caller, input, decision).await?;
    let body = Envelope::<DecisionResponse>::builder()
        .data(DecisionResponse::builder().redirect_url(redirect).build())
        .build();
    Ok((no_store_headers(), body).into_response())
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Approve,
    Decline,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct AuthorizationResponse {
    client_name: String,
    redirect_host: String,
    default_agent_name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DecisionResponse {
    redirect_url: Secret<String>,
}

impl From<AuthorizationDetails> for AuthorizationResponse {
    fn from(details: AuthorizationDetails) -> Self {
        Self::builder()
            .client_name(details.client_name)
            .redirect_host(details.redirect_host)
            .default_agent_name(details.default_agent_name)
            .build()
    }
}

fn invalid_parameter(field: &str) -> AuthError {
    AuthError::InvalidBody(vec![
        FieldError::builder()
            .field(field)
            .code("invalid")
            .message("Invalid authorization parameter.")
            .build(),
    ])
}
