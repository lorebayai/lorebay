use std::borrow::Cow;
use std::error::Error as StdError;

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{CallerError, TenantError};
use lorebay_database::is_database_timeout;
use lorebay_http::{ProblemResponse, SERVER_TIMEOUT, record_server_error, server_timeout};
use lorebay_types::CALLER_ACCOUNT_DELETED_CODE;
use sea_orm::DbErr;
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::domain::OAuthClientError;
use crate::domain::device_sign_in::DeviceError;
use crate::domain::oauth_token::TokenError;
use crate::domain::person_sign_in::LoginError;
use crate::rate_limit::RateLimitError;

#[derive(Debug, Error)]
pub(crate) enum OAuthError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("{}", CallerError::AccountStopped)]
    AccountStopped,
    #[error("device sign-in request failed")]
    Device(&'static str, Cow<'static, str>),
    #[error("device request rate limit exceeded")]
    DeviceRateLimited(u64),
    #[error("internal server error")]
    Internal,
    #[error("invalid client")]
    InvalidClient(StatusCode),
    #[error("invalid client metadata")]
    InvalidClientMetadata,
    #[error("invalid device authorization request")]
    InvalidDeviceRequest(StatusCode),
    #[error("invalid authorization grant")]
    InvalidGrant,
    #[error("invalid redirect URI")]
    InvalidRedirectUri,
    #[error("invalid registration request")]
    InvalidRequest(StatusCode),
    #[error("invalid resource")]
    InvalidTarget,
    #[error("invalid token request")]
    InvalidTokenRequest(StatusCode),
    #[error("method not allowed")]
    MethodNotAllowed,
    #[error("Not found")]
    NotFound,
    #[error("registration rate limit exceeded")]
    RateLimited(u64),
    #[error("refused registration rate limit exceeded")]
    RefusedRateLimited(u64),
    #[error("{}", SERVER_TIMEOUT.title)]
    Timeout,
    #[error("{0}")]
    TooManySignIns(String),
    #[error("unsupported grant type")]
    UnsupportedGrantType,
    #[error("{0}")]
    WrongVendor(String),
}

impl From<DeviceError> for OAuthError {
    fn from(error: DeviceError) -> Self {
        match error {
            DeviceError::AccountDeleted | DeviceError::Login(LoginError::AccountDeleted) => {
                Self::AccountDeleted
            }
            DeviceError::AccountStopped | DeviceError::Login(LoginError::AccountStopped) => {
                Self::AccountStopped
            }
            DeviceError::Tenant(error) | DeviceError::Login(LoginError::Tenant(error)) => {
                error.into()
            }
            DeviceError::AccessDenied => Self::Device(
                "access_denied",
                Cow::Borrowed("The person declined this request."),
            ),
            DeviceError::AuthorizationPending => Self::Device(
                "authorization_pending",
                Cow::Borrowed("The person has not decided yet."),
            ),
            DeviceError::DeviceNameTooLong(over) => Self::Device(
                "invalid_request",
                Cow::Owned(format!(
                    "The device_name has {} characters; the limit is {}.",
                    over.actual, over.limit
                )),
            ),
            DeviceError::ExpiredToken => Self::Device(
                "expired_token",
                Cow::Borrowed("The device sign-in request has expired."),
            ),
            DeviceError::InvalidClient => Self::Device(
                "unauthorized_client",
                Cow::Borrowed("Only the built-in CLI client may use device sign-in."),
            ),
            DeviceError::InvalidDeviceName => Self::Device(
                "invalid_request",
                Cow::Borrowed("The device_name must not contain control characters."),
            ),
            DeviceError::InvalidGrant => Self::InvalidGrant,
            DeviceError::InvalidTarget => Self::InvalidTarget,
            DeviceError::RateLimit(error) => match Self::from(error) {
                Self::RateLimited(seconds) => Self::DeviceRateLimited(seconds),
                error => error,
            },
            DeviceError::SlowDown => Self::Device(
                "slow_down",
                Cow::Borrowed("Increase the polling interval by five seconds."),
            ),
            error => Self::internal(&error, "device sign-in operation failed"),
        }
    }
}

impl From<TokenError> for OAuthError {
    fn from(error: TokenError) -> Self {
        match error {
            TokenError::AccountDeleted => Self::AccountDeleted,
            TokenError::AccountStopped => Self::AccountStopped,
            TokenError::Tenant(error) => error.into(),
            TokenError::Device(error) => error.into(),
            TokenError::InvalidGrant => Self::InvalidGrant,
            TokenError::InvalidTarget => Self::InvalidTarget,
            TokenError::TooManySignIns(detail) => Self::TooManySignIns(detail),
            TokenError::WrongVendor(detail) => Self::WrongVendor(detail),
            error => Self::internal(&error, "OAuth token operation failed"),
        }
    }
}

impl From<DbErr> for OAuthError {
    fn from(error: DbErr) -> Self {
        Self::internal(&error, "OAuth database operation failed")
    }
}

impl From<OAuthClientError> for OAuthError {
    fn from(error: OAuthClientError) -> Self {
        match error {
            OAuthClientError::RateLimit(error) => error.into(),
            error => Self::internal(&error, "could not register OAuth client"),
        }
    }
}

impl From<RateLimitError> for OAuthError {
    fn from(error: RateLimitError) -> Self {
        match error {
            RateLimitError::Exceeded { retry_after } => Self::RateLimited(
                retry_after
                    .as_secs()
                    .saturating_add(u64::from(retry_after.subsec_nanos() > 0))
                    .max(1),
            ),
            RateLimitError::Unavailable(error) => {
                Self::internal(error.as_ref(), "could not check registration rate limit")
            }
        }
    }
}

impl OAuthError {
    fn internal(error: &(dyn StdError + 'static), operation: &'static str) -> Self {
        if is_database_timeout(error) {
            tracing::warn!(%error, "{operation}");
            Self::Timeout
        } else {
            record_server_error(operation, error);
            Self::Internal
        }
    }

    fn details(&self) -> (StatusCode, &'static str, Cow<'_, str>) {
        if let Self::Device(code, description) = self {
            return (
                StatusCode::BAD_REQUEST,
                code,
                Cow::Borrowed(description.as_ref()),
            );
        }
        let (status, code, description) = self.static_details();
        let description = match self {
            Self::RateLimited(seconds) | Self::RefusedRateLimited(seconds) => {
                Cow::Owned(try_again(description, *seconds))
            }
            Self::TooManySignIns(detail) | Self::WrongVendor(detail) => {
                Cow::Borrowed(detail.as_str())
            }
            Self::AccountStopped => Cow::Owned(CallerError::AccountStopped.to_string()),
            _ => Cow::Borrowed(description),
        };
        (status, code, description)
    }

    fn static_details(&self) -> (StatusCode, &'static str, &'static str) {
        match *self {
            Self::AccountDeleted => (
                StatusCode::BAD_REQUEST,
                "invalid_grant",
                "This account was deleted.",
            ),
            // `details` words it from Core's catalog, as every stopped refusal is.
            Self::AccountStopped => (StatusCode::BAD_REQUEST, "access_denied", ""),
            Self::DeviceRateLimited(_) => device_rate_limit_details(),
            Self::Device(..) => (StatusCode::BAD_REQUEST, "", ""),
            Self::InvalidDeviceRequest(status) => (
                status,
                "invalid_request",
                "Expected a form-encoded device authorization request with client_id.",
            ),
            Self::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "server_error",
                "An internal error occurred.",
            ),
            Self::InvalidClient(status) => invalid_client_details(status),
            Self::InvalidClientMetadata => (
                StatusCode::BAD_REQUEST,
                "invalid_client_metadata",
                "Unsupported or invalid client metadata.",
            ),
            Self::InvalidRedirectUri => invalid_redirect_uri_details(),
            Self::InvalidGrant => invalid_grant_details(),
            Self::InvalidRequest(status) => (
                status,
                "invalid_client_metadata",
                "Expected a JSON client registration object.",
            ),
            Self::InvalidTarget => (
                StatusCode::BAD_REQUEST,
                "invalid_target",
                "The resource must be a namespace MCP URL or the API base URL.",
            ),
            Self::InvalidTokenRequest(status) => (
                status,
                "invalid_request",
                "Expected a form-encoded token request with the required parameters.",
            ),
            Self::MethodNotAllowed => (
                StatusCode::METHOD_NOT_ALLOWED,
                "invalid_request",
                "The request method is not supported.",
            ),
            Self::NotFound => (StatusCode::NOT_FOUND, "not_found.generic", "Not found"),
            Self::RateLimited(_) => registration_rate_limit_details(STORED_LIMIT_CAUSE),
            Self::RefusedRateLimited(_) => registration_rate_limit_details(REFUSED_LIMIT_CAUSE),
            Self::Timeout => timeout_details(),
            Self::TooManySignIns(_) | Self::WrongVendor(_) => invalid_grant_details(),
            Self::UnsupportedGrantType => (
                StatusCode::BAD_REQUEST,
                "unsupported_grant_type",
                "The grant type is not supported.",
            ),
        }
    }
}

impl IntoResponse for OAuthError {
    fn into_response(self) -> Response {
        let mut response = if matches!(self, Self::Timeout) {
            (no_store_headers(), ProblemResponse::from(server_timeout())).into_response()
        } else {
            let (status, code, description) = self.details();
            let body = Json(
                ErrorResponse::builder()
                    .error(code)
                    .error_description(description)
                    .code(
                        matches!(self, Self::AccountDeleted).then_some(CALLER_ACCOUNT_DELETED_CODE),
                    )
                    .build(),
            );
            (status, no_store_headers(), body).into_response()
        };
        // RFC 6749 asks a 401 to name the scheme the client tried.
        if matches!(self, Self::InvalidClient(StatusCode::UNAUTHORIZED)) {
            let scheme = HeaderValue::from_static("Basic");
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, scheme);
        }
        let wait = match self {
            Self::RateLimited(seconds)
            | Self::RefusedRateLimited(seconds)
            | Self::DeviceRateLimited(seconds) => Some(seconds),
            _ => None,
        };
        if let Some(seconds) = wait
            && let Ok(value) = seconds.to_string().parse()
        {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        response
    }
}

pub fn no_store_headers() -> [(header::HeaderName, &'static str); 2] {
    [
        (header::CACHE_CONTROL, "no-store"),
        (header::PRAGMA, "no-cache"),
    ]
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ErrorResponse<'a> {
    error: &'static str,
    error_description: Cow<'a, str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<&'static str>,
}

fn invalid_client_details(status: StatusCode) -> (StatusCode, &'static str, &'static str) {
    (
        status,
        "invalid_client",
        "An app that identifies by a document sends no client credentials.",
    )
}

fn timeout_details() -> (StatusCode, &'static str, &'static str) {
    (
        StatusCode::from_u16(SERVER_TIMEOUT.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        SERVER_TIMEOUT.code,
        SERVER_TIMEOUT.title,
    )
}

fn device_rate_limit_details() -> (StatusCode, &'static str, &'static str) {
    (
        StatusCode::TOO_MANY_REQUESTS,
        "slow_down",
        "Too many device sign-in attempts; retry after the indicated wait.",
    )
}

impl From<TenantError> for OAuthError {
    fn from(error: TenantError) -> Self {
        if matches!(error, TenantError::NotFound) {
            Self::NotFound
        } else {
            Self::internal(&error, "tenant check failed")
        }
    }
}

const STORED_LIMIT_CAUSE: &str = "Too many clients were registered from this network address.";
const REFUSED_LIMIT_CAUSE: &str = "Too many invalid registrations came from this network address.";

fn registration_rate_limit_details(
    cause: &'static str,
) -> (StatusCode, &'static str, &'static str) {
    (StatusCode::TOO_MANY_REQUESTS, "slow_down", cause)
}

fn try_again(cause: &str, seconds: u64) -> String {
    match seconds.div_ceil(60) {
        1 => format!("{cause} Try again in 1 minute."),
        minutes => format!("{cause} Try again in {minutes} minutes."),
    }
}

fn invalid_redirect_uri_details() -> (StatusCode, &'static str, &'static str) {
    (
        StatusCode::BAD_REQUEST,
        "invalid_redirect_uri",
        "Redirect URIs must use HTTPS or HTTP on loopback, without credentials or fragments.",
    )
}

fn invalid_grant_details() -> (StatusCode, &'static str, &'static str) {
    (
        StatusCode::BAD_REQUEST,
        "invalid_grant",
        "The authorization grant is invalid, expired or belongs to another client.",
    )
}
