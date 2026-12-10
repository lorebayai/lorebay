use axum::extract::rejection::PathRejection;
use axum::extract::{Path, Request, State};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_http::{ApiTime, ClientIp};
use lorebay_types::{Clock, Secret};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::caller::VerifiedCaller;
use crate::domain::device_sign_in::{
    self, DeviceDecision, DeviceDetails, DeviceError, DeviceVerification,
};
use crate::domain::session::retry_at;
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, internal_problem, not_found_problem, read_json};
use crate::rate_limit::RateLimitError;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct DecisionRequest {
    decision: Decision,
}

pub(crate) async fn read(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Extension(ClientIp(address)): Extension<ClientIp>,
    path: Result<Path<Secret<String>>, PathRejection>,
) -> Result<Response, AuthProblem> {
    let Path(user_code) = path.map_err(|_| not_found_problem())?;
    let details = device_sign_in::read_device_request(
        &state,
        state.database.connection(),
        &caller,
        DeviceVerification::builder()
            .user_code(user_code)
            .address(address)
            .build(),
    )
    .await
    .map_err(|error| device_problem(state.clock.as_ref(), error))?;
    Ok((no_store_headers(), Json(DeviceResponse::from(details))).into_response())
}

pub(crate) async fn decide(
    State(state): State<AuthState>,
    caller: VerifiedCaller,
    Extension(ClientIp(address)): Extension<ClientIp>,
    path: Result<Path<Secret<String>>, PathRejection>,
    request: Request,
) -> Result<Response, AuthProblem> {
    let Path(user_code) = path.map_err(|_| not_found_problem())?;
    let input: DecisionRequest = read_json(request, &state).await?;
    let decision = match input.decision {
        Decision::Confirm => DeviceDecision::Approve,
        Decision::Decline => DeviceDecision::Decline,
    };
    device_sign_in::decide_device_request(
        &state,
        &state.database,
        &caller,
        DeviceVerification::builder()
            .user_code(user_code)
            .address(address)
            .build(),
        decision,
    )
    .await
    .map_err(|error| device_problem(state.clock.as_ref(), error))?;
    Ok((
        no_store_headers(),
        Json(
            DeviceDecisionResponse::builder()
                .outcome("done")
                .decision(input.decision)
                .build(),
        ),
    )
        .into_response())
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Confirm,
    Decline,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceResponse {
    user_code: Secret<String>,
    device_name: String,
    expires_at: ApiTime,
    namespaces: Vec<DeviceNamespaceResponse>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceNamespaceResponse {
    id: String,
    slug: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceDecisionResponse {
    outcome: &'static str,
    decision: Decision,
}

impl From<DeviceDetails> for DeviceResponse {
    fn from(details: DeviceDetails) -> Self {
        Self::builder()
            .user_code(details.user_code)
            .device_name(details.device_name)
            .expires_at(details.expires_at)
            .namespaces(
                details
                    .namespaces
                    .into_iter()
                    .map(|tenant| {
                        DeviceNamespaceResponse::builder()
                            .id(tenant.id)
                            .slug(tenant.slug)
                            .name(tenant.name)
                            .build()
                    })
                    .collect::<Vec<_>>(),
            )
            .build()
    }
}

fn device_problem(clock: &dyn Clock, error: DeviceError) -> AuthProblem {
    match error {
        DeviceError::RateLimit(RateLimitError::Exceeded { retry_after }) => {
            match retry_at(clock, retry_after) {
                Ok(retry_at) => AuthProblem::locked(retry_after, retry_at),
                Err(error) => {
                    internal_problem(error.as_ref(), "device verification rate limit").into()
                }
            }
        }
        other => AuthProblem::from(other),
    }
}
