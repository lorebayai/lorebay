use std::error::Error as StdError;

use axum::extract::rejection::JsonRejection;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{CallerError as LibraryCallerError, Refusal, RefusalKind, TenantError};
use lorebay_database::is_database_timeout;
use lorebay_http::{CALLER_ACCOUNT_DELETED, SERVER_TIMEOUT};
use lorebay_problem::{
    ABOUT_BLANK, BodyRejection, FieldError, ProblemDetails, invalid_json as body_rejection,
};
use thiserror::Error;

use crate::domain::access::AccessError;
use crate::domain::caller::PersonCallerError;
use crate::domain::person_sign_in::LoginError;

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("This account was deleted.")]
    AccountDeleted,
    #[error("Agent not found")]
    AgentNotFound(Vec<FieldError>),
    #[error("Internal Server Error")]
    Internal,
    #[error("Bad Request")]
    InvalidBody(Vec<FieldError>),
    #[error("Bad Request")]
    InvalidPath(Vec<FieldError>),
    #[error("Bad Request")]
    InvalidQuery(Vec<FieldError>),
    #[error("{message}")]
    Library {
        code: &'static str,
        message: String,
        status: StatusCode,
    },
    #[error("Payload Too Large")]
    PayloadTooLarge,
    #[error("A person's sign-in is required")]
    PersonRequired,
    #[error("Too Many Requests")]
    RateLimited(u64),
    #[error("{}", SERVER_TIMEOUT.title)]
    Timeout,
    #[error("Unauthorized")]
    Unauthorized,
}

impl AuthError {
    pub(crate) fn internal(error: &(dyn StdError + 'static), operation: &'static str) -> Self {
        if is_database_timeout(error) {
            tracing::warn!(%error, "{operation}");
            Self::Timeout
        } else {
            tracing::error!(%error, "{operation}");
            Self::Internal
        }
    }

    fn parts(&self) -> (StatusCode, &'static str) {
        match self {
            Self::AccountDeleted => (
                StatusCode::from_u16(CALLER_ACCOUNT_DELETED.status)
                    .unwrap_or(StatusCode::UNAUTHORIZED),
                CALLER_ACCOUNT_DELETED.code,
            ),
            Self::AgentNotFound(_) => (StatusCode::NOT_FOUND, "agent.not_found"),
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "server.internal"),
            Self::InvalidBody(_) => (StatusCode::BAD_REQUEST, "request.invalid_body"),
            Self::InvalidPath(_) => (StatusCode::BAD_REQUEST, "request.invalid_path"),
            Self::InvalidQuery(_) => (StatusCode::BAD_REQUEST, "request.invalid_query"),
            Self::Library { status, code, .. } => (*status, code),
            Self::PayloadTooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "request.body_too_large"),
            Self::PersonRequired => (StatusCode::FORBIDDEN, "auth.person_required"),
            Self::RateLimited(_) => (StatusCode::TOO_MANY_REQUESTS, "auth.rate_limited"),
            Self::Timeout => (
                StatusCode::from_u16(SERVER_TIMEOUT.status)
                    .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                SERVER_TIMEOUT.code,
            ),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "auth.unauthorized"),
        }
    }
}

impl From<AccessError> for AuthError {
    fn from(error: AccessError) -> Self {
        match error {
            AccessError::AccountDeleted => Self::AccountDeleted,
            AccessError::Tenant(error) => error.into(),
            AccessError::Unauthorized => Self::Unauthorized,
            error => Self::internal(&error, "caller verification failed"),
        }
    }
}

impl From<PersonCallerError> for AuthError {
    fn from(error: PersonCallerError) -> Self {
        match error {
            PersonCallerError::PersonRequired => Self::PersonRequired,
        }
    }
}

impl From<LoginError> for AuthError {
    fn from(error: LoginError) -> Self {
        match error {
            LoginError::AccountDeleted => Self::AccountDeleted,
            LoginError::Caller(error) => error.into(),
            LoginError::RateLimited(wait) => Self::RateLimited(wait),
            LoginError::Tenant(error) => error.into(),
            LoginError::Unauthorized => Self::Unauthorized,
            error => Self::internal(&error, "sign-in operation failed"),
        }
    }
}

impl From<LibraryCallerError> for AuthError {
    fn from(error: LibraryCallerError) -> Self {
        let message = match error {
            LibraryCallerError::AgentRequired => "An agent sign-in is required",
            LibraryCallerError::PersonRequired => "A person's sign-in is required",
            LibraryCallerError::Refused(refusal) => return refused(refusal),
            _ => return Self::internal(&error, "library operation failed"),
        };
        Self::Library {
            code: error.code(),
            message: message.to_owned(),
            status: StatusCode::FORBIDDEN,
        }
    }
}

impl From<AuthError> for ProblemDetails {
    fn from(error: AuthError) -> Self {
        let (status, code) = error.parts();
        let title = error.to_string();
        let errors = match error {
            AuthError::AgentNotFound(errors)
            | AuthError::InvalidBody(errors)
            | AuthError::InvalidPath(errors)
            | AuthError::InvalidQuery(errors) => errors,
            _ => Vec::new(),
        };
        Self::builder()
            .problem_type(ABOUT_BLANK)
            .title(title)
            .status(status.as_u16())
            .code(code)
            .errors(errors)
            .build()
    }
}

impl IntoResponse for AuthError {
    fn into_response(self) -> Response {
        let (status, _) = self.parts();
        let wait = match &self {
            Self::RateLimited(wait) => Some(*wait),
            Self::Timeout => Some(1),
            _ => None,
        };
        let problem = ProblemDetails::from(self);
        let mut response = problem.into_response();
        if let Some(wait) = wait
            && let Ok(value) = wait.to_string().parse()
        {
            response.headers_mut().insert(header::RETRY_AFTER, value);
        }
        if status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

pub(crate) fn invalid_json(error: JsonRejection) -> AuthError {
    match body_rejection(error) {
        BodyRejection::InvalidBody(errors) => AuthError::InvalidBody(errors),
        BodyRejection::PayloadTooLarge => AuthError::PayloadTooLarge,
    }
}

impl From<TenantError> for AuthError {
    fn from(error: TenantError) -> Self {
        if !matches!(error, TenantError::NotFound) {
            return Self::internal(&error, "tenant check failed");
        }
        Self::Library {
            code: error.code(),
            message: error.to_string(),
            status: StatusCode::NOT_FOUND,
        }
    }
}

fn refused(refusal: Refusal) -> AuthError {
    let status = match refusal.kind {
        RefusalKind::Limit => StatusCode::PAYMENT_REQUIRED,
        RefusalKind::Rule => StatusCode::FORBIDDEN,
    };
    AuthError::Library {
        code: refusal.code,
        message: refusal.sentence,
        status,
    }
}
