use std::collections::BTreeMap;
use std::net::IpAddr;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_core::CallerError;
use lorebay_http::{ApiTime, ClientIp, malformed};
use lorebay_types::Secret;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::caller::bearer;
use crate::domain::session::{
    PasswordSessionInput, SessionCreated, create_password_session, valid_device_id,
};
use crate::hosted::{DeviceHeaders, HostedSessionError, start_hosted_session};
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, field_problem, internal_problem, read_json, require_non_empty};

const CLIENT_AGENT_HEADER: &str = "Lorebay-Client-Agent";
const DEVICE_HEADER: &str = "Lorebay-Device";
const HOSTED_METHOD: &str = "hosted";
const PASSWORD_METHOD: &str = "password";

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct CreateSessionRequest {
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
    #[serde(default, deserialize_with = "present_field")]
    login: Option<Value>,
    method: String,
    #[serde(default, deserialize_with = "present_field")]
    password: Option<Secret<Value>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreateSessionResponse {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    access_token: Option<Secret<String>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    expires_at: Option<ApiTime>,
    outcome: &'static str,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    refresh_token: Option<Secret<String>>,
    session: SessionSummary,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionSummary {
    id: String,
    method: String,
    new_device: bool,
    signed_in_at: ApiTime,
}

impl From<SessionCreated> for CreateSessionResponse {
    fn from(created: SessionCreated) -> Self {
        Self::builder()
            .outcome("done")
            .session(
                SessionSummary::builder()
                    .id(created.session_id.to_string())
                    .method(PASSWORD_METHOD)
                    .signed_in_at(created.signed_in_at)
                    .new_device(created.new_device)
                    .build(),
            )
            .access_token(Some(created.access_token))
            .refresh_token(Some(created.refresh_token))
            .expires_at(Some(created.expires_at))
            .build()
    }
}

impl From<HostedSessionError> for AuthProblem {
    fn from(error: HostedSessionError) -> Self {
        match error {
            HostedSessionError::Inbound(error) => Self::from(error),
            HostedSessionError::Internal(error) => {
                internal_problem(error.as_ref(), "hosted session creation").into()
            }
            HostedSessionError::SessionEnded => CallerError::SessionEnded.into(),
            HostedSessionError::Unauthorized => Self::unauthorized(),
        }
    }
}

pub(crate) async fn create(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let device = DeviceHeaders::builder()
        .device_id(device_header(&headers)?)
        .client_agent(
            headers
                .get(CLIENT_AGENT_HEADER)
                .and_then(|value| value.to_str().ok()),
        )
        .build();
    let request: CreateSessionRequest = read_json(request, &state).await?;
    match request.method.as_str() {
        HOSTED_METHOD => create_hosted(&state, &headers, &device, &request).await,
        method => {
            let login = password_field(request.login.as_ref())?;
            let password = password_field(request.password.as_ref().map(Secret::expose))?;
            if method != PASSWORD_METHOD {
                return Err(
                    field_problem("method", "invalid", "Unsupported sign-in method.").into(),
                );
            }
            if let Some(field) = request.extra.keys().next() {
                return Err(unaccepted_field(field));
            }
            create_password(&state, address, &device, login, password).await
        }
    }
}

async fn create_password(
    state: &AuthState,
    address: IpAddr,
    device: &DeviceHeaders<'_>,
    login: &str,
    password: &str,
) -> Result<Response, AuthProblem> {
    require_non_empty("login", login)?;
    require_non_empty("password", password)?;
    let created = create_password_session(
        state,
        PasswordSessionInput::builder()
            .address(address)
            .client_agent(device.client_agent)
            .device_id(device.device_id)
            .login(login)
            .password(Secret::from(password.to_owned()))
            .build(),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        no_store_headers(),
        Json(CreateSessionResponse::from(created)),
    )
        .into_response())
}

async fn create_hosted(
    state: &AuthState,
    headers: &HeaderMap,
    device: &DeviceHeaders<'_>,
    request: &CreateSessionRequest,
) -> Result<Response, AuthProblem> {
    let forbidden = request
        .extra
        .keys()
        .next()
        .map(String::as_str)
        .or(request.login.is_some().then_some("login"))
        .or(request.password.is_some().then_some("password"));
    if let Some(field) = forbidden {
        return Err(unaccepted_field(field));
    }
    let bearer = bearer(headers).ok_or_else(AuthProblem::unauthorized)?;
    let hosted = start_hosted_session(state, &bearer, device).await?;
    let status = if hosted.created {
        StatusCode::CREATED
    } else {
        StatusCode::OK
    };
    let response = CreateSessionResponse::builder()
        .outcome("done")
        .session(
            SessionSummary::builder()
                .id(hosted.session_id.to_string())
                .method(hosted.method)
                .new_device(hosted.new_device)
                .signed_in_at(hosted.signed_in_at)
                .build(),
        )
        .build();
    Ok((status, no_store_headers(), Json(response)).into_response())
}

fn present_field<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    T::deserialize(deserializer).map(Some)
}

fn password_field(value: Option<&Value>) -> Result<&str, AuthProblem> {
    match value {
        None | Some(Value::Null) => Ok(""),
        Some(Value::String(value)) => Ok(value),
        Some(_) => Err(malformed().into()),
    }
}

fn unaccepted_field(field: &str) -> AuthProblem {
    field_problem(field, "invalid", format!("`{field}` is not accepted.")).into()
}

fn device_header(headers: &HeaderMap) -> Result<&str, AuthProblem> {
    let mut values = headers.get_all(DEVICE_HEADER).iter();
    let Some(first) = values.next() else {
        return Err(field_problem(
            DEVICE_HEADER,
            "required",
            "Lorebay-Device header is required.",
        )
        .into());
    };
    if values.next().is_some() {
        return Err(
            field_problem(DEVICE_HEADER, "invalid", "Lorebay-Device must appear once.").into(),
        );
    }
    first
        .to_str()
        .ok()
        .filter(|value| valid_device_id(value))
        .ok_or_else(|| {
            field_problem(
                DEVICE_HEADER,
                "invalid",
                "Lorebay-Device must be a 256-bit base64url identifier.",
            )
            .into()
        })
}
