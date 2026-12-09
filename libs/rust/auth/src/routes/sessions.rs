use std::collections::BTreeMap;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use lorebay_http::{ApiTime, ClientIp};
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::session::{
    PasswordSessionInput, SessionCreated, create_password_session, valid_device_id,
};
use crate::oauth::no_store_headers;
use crate::problem::{AuthProblem, field_problem, read_json, require_non_empty};

const CLIENT_AGENT_HEADER: &str = "Lorebay-Client-Agent";
const DEVICE_HEADER: &str = "Lorebay-Device";
const PASSWORD_METHOD: &str = "password";

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct CreateSessionRequest {
    #[serde(flatten)]
    extra: BTreeMap<String, Value>,
    #[serde(default)]
    login: Option<String>,
    method: String,
    #[serde(default)]
    password: Option<Secret<String>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct CreateSessionResponse {
    access_token: Secret<String>,
    expires_at: ApiTime,
    outcome: &'static str,
    refresh_token: Secret<String>,
    session: SessionSummary,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct SessionSummary {
    id: String,
    method: &'static str,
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
            .access_token(created.access_token)
            .refresh_token(created.refresh_token)
            .expires_at(created.expires_at)
            .build()
    }
}

pub(crate) async fn create(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    headers: HeaderMap,
    request: Request,
) -> Result<Response, AuthProblem> {
    let device_id = device_header(&headers)?;
    let request: CreateSessionRequest = read_json(request, &state).await?;
    if request.method != PASSWORD_METHOD {
        return Err(field_problem("method", "invalid", "Unsupported sign-in method.").into());
    }
    if let Some(field) = request.extra.keys().next() {
        return Err(field_problem(field, "invalid", format!("`{field}` is not accepted.")).into());
    }
    let login = request.login.as_deref().unwrap_or_default();
    require_non_empty("login", login)?;
    let password = request
        .password
        .unwrap_or_else(|| Secret::from(String::new()));
    require_non_empty("password", password.expose())?;
    let client_agent = headers
        .get(CLIENT_AGENT_HEADER)
        .and_then(|value| value.to_str().ok());
    let created = create_password_session(
        &state,
        PasswordSessionInput::builder()
            .address(address)
            .client_agent(client_agent)
            .device_id(device_id)
            .login(login.to_owned())
            .password(password)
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
