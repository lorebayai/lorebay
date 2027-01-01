use axum::extract::State;
use axum::extract::rejection::FormRejection;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Form, Json};
use lorebay_http::{ClientIp, RequestId};
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::error::{OAuthError, no_store_headers};
use crate::AuthState;
use crate::domain::device_sign_in::{cancel_device_code, request_device_code, verification_uris};
use crate::telemetry::{AuthFlow, record_oauth_result};

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct DeviceRequest {
    client_id: String,
    #[builder(default = None)]
    #[serde(default)]
    device_name: Option<String>,
}

pub(super) async fn request(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    request_id: Option<Extension<RequestId>>,
    body: Result<Form<DeviceRequest>, FormRejection>,
) -> Result<Response, OAuthError> {
    let Form(input) = body.map_err(|error| {
        OAuthError::InvalidDeviceRequest(match error.status() {
            StatusCode::UNPROCESSABLE_ENTITY => StatusCode::BAD_REQUEST,
            status => status,
        })
    })?;
    if input.client_id.is_empty() {
        return Err(OAuthError::InvalidDeviceRequest(StatusCode::BAD_REQUEST));
    }
    let result = request_device_code(
        &state,
        &state.database,
        address,
        &input.client_id,
        input.device_name.as_deref(),
    )
    .await
    .map_err(OAuthError::from);
    record_oauth_result(
        AuthFlow::DeviceCode,
        &result,
        request_id.as_ref().map(|Extension(id)| id),
    );
    let codes = result?;
    let (verification_uri, verification_uri_complete) = verification_uris(&state, &codes.user_code);
    let body = DeviceResponse::builder()
        .verification_uri_complete(verification_uri_complete)
        .verification_uri(verification_uri)
        .device_code(codes.device_code)
        .user_code(codes.user_code)
        .expires_in(state.settings.device.code.as_secs())
        .interval(state.settings.device.poll.as_secs())
        .build();
    Ok((no_store_headers(), Json(body)).into_response())
}

#[derive(Deserialize)]
pub(super) struct DeviceCancelRequest {
    client_id: String,
    device_code: Secret<String>,
}

pub(super) async fn cancel(
    State(state): State<AuthState>,
    body: Result<Form<DeviceCancelRequest>, FormRejection>,
) -> Result<Response, OAuthError> {
    let Form(input) = body.map_err(|error| {
        OAuthError::InvalidDeviceRequest(match error.status() {
            StatusCode::UNPROCESSABLE_ENTITY => StatusCode::BAD_REQUEST,
            status => status,
        })
    })?;
    if input.client_id.is_empty() || input.device_code.expose().is_empty() {
        return Err(OAuthError::InvalidDeviceRequest(StatusCode::BAD_REQUEST));
    }
    cancel_device_code(&state, &input.client_id, &input.device_code).await?;
    Ok((StatusCode::NO_CONTENT, no_store_headers()).into_response())
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct DeviceResponse {
    device_code: Secret<String>,
    user_code: Secret<String>,
    verification_uri: String,
    verification_uri_complete: Secret<String>,
    expires_in: u64,
    interval: u64,
}
