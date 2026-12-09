use std::collections::BTreeMap;
use std::error::Error as StdError;
use std::time::Duration;

use axum::extract::State;
use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use chrono::SecondsFormat;
use lorebay_database::is_database_timeout;
use lorebay_http::{
    ApiTime, CALLER_ACCOUNT_DELETED, ClientIp, SERVER_INTERNAL, SERVER_TIMEOUT, validation_failed,
};
use lorebay_problem::{
    BodyRejection, ErrorCode, ExitCodes, InvalidField, PROBLEM_JSON, Problem, ProblemDocument,
    invalid_json as body_rejection,
};
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;

use crate::AuthState;
use crate::domain::session::{
    PasswordSessionInput, SessionCreated, SessionError, create_password_session, valid_device_id,
};
use crate::oauth::no_store_headers;

const CLIENT_AGENT_HEADER: &str = "Lorebay-Client-Agent";
const DEVICE_HEADER: &str = "Lorebay-Device";
const PASSWORD_METHOD: &str = "password";
const REQUEST_BODY_TOO_LARGE: ErrorCode = ErrorCode {
    code: "request.body_too_large",
    status: 413,
    title: "Payload Too Large",
    exit_code: 2,
};
const REQUEST_INVALID_BODY: ErrorCode = ErrorCode {
    code: "request.invalid_body",
    status: 400,
    title: "Bad Request",
    exit_code: 2,
};
const SECOND: Duration = Duration::from_secs(1);
const SIGN_IN_FAILED: ErrorCode = ErrorCode {
    code: "sign_in.failed",
    status: 401,
    title: "Sign-in failed",
    exit_code: 1,
};
const SIGN_IN_LOCKED: ErrorCode = ErrorCode {
    code: "sign_in.locked",
    status: 429,
    title: "Too many tries",
    exit_code: 1,
};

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

#[derive(Debug, Serialize)]
struct SessionProblemBody {
    #[serde(flatten)]
    document: ProblemDocument,
    #[serde(skip_serializing_if = "Option::is_none")]
    retry_at: Option<ApiTime>,
}

pub(crate) struct SessionProblem(Box<SessionProblemInner>);

struct SessionProblemInner {
    problem: Problem,
    retry_at: Option<ApiTime>,
}

impl From<Problem> for SessionProblem {
    fn from(problem: Problem) -> Self {
        Self(Box::new(SessionProblemInner {
            problem,
            retry_at: None,
        }))
    }
}

impl From<SessionError> for SessionProblem {
    fn from(error: SessionError) -> Self {
        match error {
            SessionError::AccountDeleted => Problem::builder()
                .code(CALLER_ACCOUNT_DELETED)
                .detail(error.to_string())
                .build()
                .into(),
            SessionError::Failed => Problem::builder()
                .code(SIGN_IN_FAILED)
                .detail("That username and password don't match.")
                .build()
                .into(),
            SessionError::Locked {
                retry_after,
                retry_at,
            } => {
                let formatted_retry_at = retry_at.0.to_rfc3339_opts(SecondsFormat::Millis, true);
                Self(Box::new(SessionProblemInner {
                    problem: Problem::builder()
                        .code(SIGN_IN_LOCKED)
                        .detail(format!(
                            "Too many tries. Try again at {formatted_retry_at}."
                        ))
                        .retry_after(Some(retry_after))
                        .build(),
                    retry_at: Some(retry_at),
                }))
            }
            SessionError::Database(error) => internal_problem(&error),
            SessionError::Internal(error) => internal_problem(error.as_ref()),
        }
    }
}

impl IntoResponse for SessionProblem {
    fn into_response(self) -> Response {
        let SessionProblemInner { problem, retry_at } = *self.0;
        let status =
            StatusCode::from_u16(problem.code.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let delay = problem
            .retry_after
            .or((status == StatusCode::SERVICE_UNAVAILABLE).then_some(SECOND));
        let body = SessionProblemBody {
            document: problem.document(ExitCodes::Include),
            retry_at,
        };
        let mut response =
            (status, [(header::CONTENT_TYPE, PROBLEM_JSON)], Json(body)).into_response();
        if let Some(delay) = delay {
            let seconds = delay.as_nanos().div_ceil(SECOND.as_nanos()).max(1);
            if let Ok(value) = seconds.to_string().parse() {
                response.headers_mut().insert(header::RETRY_AFTER, value);
            }
        }
        if retry_at.is_none() {
            response.extensions_mut().insert(Box::new(problem));
        }
        response
    }
}

pub(crate) async fn create(
    State(state): State<AuthState>,
    Extension(ClientIp(address)): Extension<ClientIp>,
    headers: HeaderMap,
    request: Result<Json<CreateSessionRequest>, JsonRejection>,
) -> Result<Response, SessionProblem> {
    let device_id = device_header(&headers)?;
    let Json(request) = request.map_err(invalid_session_json)?;
    if request.method != PASSWORD_METHOD {
        return Err(field_problem(
            "method",
            "invalid",
            "Unsupported sign-in method.",
        ));
    }
    if let Some(field) = request.extra.keys().next() {
        return Err(invalid_body_problem(vec![
            InvalidField::builder()
                .field(field)
                .code("invalid")
                .detail(format!("`{field}` is not accepted."))
                .build(),
        ]));
    }
    let login = require_field("login", request.login.as_deref())?.to_owned();
    let password = require_secret("password", request.password)?;
    let client_agent = headers
        .get(CLIENT_AGENT_HEADER)
        .and_then(|value| value.to_str().ok());
    let created = create_password_session(
        &state,
        PasswordSessionInput::builder()
            .address(address)
            .client_agent(client_agent)
            .device_id(device_id)
            .login(login)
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

fn device_header(headers: &HeaderMap) -> Result<&str, SessionProblem> {
    let mut values = headers.get_all(DEVICE_HEADER).iter();
    let Some(first) = values.next() else {
        return Err(field_problem(
            DEVICE_HEADER,
            "required",
            "Lorebay-Device header is required.",
        ));
    };
    if values.next().is_some() {
        return Err(field_problem(
            DEVICE_HEADER,
            "invalid",
            "Lorebay-Device must appear once.",
        ));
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
        })
}

fn field_problem(field: &str, code: &str, detail: &str) -> SessionProblem {
    validation_failed(vec![
        InvalidField::builder()
            .field(field)
            .code(code)
            .detail(detail)
            .build(),
    ])
    .into()
}

fn internal_problem(error: &(dyn StdError + 'static)) -> SessionProblem {
    if is_database_timeout(error) {
        tracing::warn!(%error, "session operation timed out");
        Problem::builder()
            .code(SERVER_TIMEOUT)
            .detail("The server is busy. Try again in a moment.")
            .retry_after(Some(SECOND))
            .build()
            .into()
    } else {
        tracing::error!(%error, "session operation failed");
        Problem::builder()
            .code(SERVER_INTERNAL)
            .detail("Something went wrong. Try again.")
            .build()
            .into()
    }
}

fn invalid_body_problem(errors: Vec<InvalidField>) -> SessionProblem {
    Problem::builder()
        .code(REQUEST_INVALID_BODY)
        .detail("Lorebay couldn't read this call.")
        .errors(errors)
        .build()
        .into()
}

fn invalid_session_json(error: JsonRejection) -> SessionProblem {
    match body_rejection(error) {
        BodyRejection::InvalidBody(errors) => invalid_body_problem(
            errors
                .into_iter()
                .map(|error| {
                    InvalidField::builder()
                        .field(error.field)
                        .code(error.code)
                        .detail(error.message)
                        .build()
                })
                .collect(),
        ),
        BodyRejection::PayloadTooLarge => Problem::builder()
            .code(REQUEST_BODY_TOO_LARGE)
            .detail("This call body is too large.")
            .build()
            .into(),
    }
}

fn require_field<'a>(field: &str, value: Option<&'a str>) -> Result<&'a str, SessionProblem> {
    match value {
        Some(value) if !value.is_empty() => Ok(value),
        _ => Err(field_problem(field, "required", "Must not be empty.")),
    }
}

fn require_secret(
    field: &str,
    value: Option<Secret<String>>,
) -> Result<Secret<String>, SessionProblem> {
    match value {
        Some(value) if !value.expose().is_empty() => Ok(value),
        _ => Err(field_problem(field, "required", "Must not be empty.")),
    }
}
