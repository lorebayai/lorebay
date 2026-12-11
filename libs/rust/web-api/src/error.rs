use std::error::Error as StdError;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{CallerError as LibraryCallerError, Refusal, RefusalKind, TenantError};
use lorebay_database::is_database_timeout;
use lorebay_http::SERVER_TIMEOUT;
use lorebay_problem::{ABOUT_BLANK, FieldError, ProblemDetails};
use thiserror::Error;

/// Renders problem documents with WWW-Authenticate: Bearer on 401 and Retry-After: 1 on database-timeout 503.
#[derive(Debug, Error)]
pub enum WebApiError {
    #[error("Internal Server Error")]
    Internal,
    #[error("{message}")]
    Library {
        status: StatusCode,
        code: &'static str,
        message: String,
        errors: Vec<FieldError>,
    },
    #[error("{}", SERVER_TIMEOUT.title)]
    Timeout,
    #[error("Unauthorized")]
    Unauthorized,
}

impl WebApiError {
    pub(crate) fn internal(error: &(dyn StdError + 'static), operation: &'static str) -> Self {
        if is_database_timeout(error) {
            tracing::warn!(%error, "{operation}");
            Self::Timeout
        } else {
            tracing::error!(%error, "{operation}");
            Self::Internal
        }
    }

    fn library(status: StatusCode, code: &'static str, error: impl StdError + 'static) -> Self {
        if status == StatusCode::INTERNAL_SERVER_ERROR {
            return Self::internal(&error, "library operation failed");
        }
        Self::Library {
            status,
            code,
            message: error.to_string(),
            errors: Vec::new(),
        }
    }

    fn parts(&self) -> (StatusCode, &'static str) {
        match self {
            Self::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "server.internal"),
            Self::Library { status, code, .. } => (*status, code),
            Self::Timeout => (
                StatusCode::from_u16(SERVER_TIMEOUT.status)
                    .unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
                SERVER_TIMEOUT.code,
            ),
            Self::Unauthorized => (StatusCode::UNAUTHORIZED, "auth.unauthorized"),
        }
    }
}

impl From<TenantError> for WebApiError {
    fn from(error: TenantError) -> Self {
        let status = if matches!(error, TenantError::NotFound) {
            StatusCode::NOT_FOUND
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        Self::library(status, error.code(), error)
    }
}

impl From<LibraryCallerError> for WebApiError {
    fn from(error: LibraryCallerError) -> Self {
        let message = match error {
            LibraryCallerError::AccountDeleted
            | LibraryCallerError::CliSignInEnded { .. }
            | LibraryCallerError::SessionEnded => {
                return Self::library(StatusCode::UNAUTHORIZED, error.code(), error);
            }
            LibraryCallerError::AgentRequired => "An agent sign-in is required",
            LibraryCallerError::PersonRequired => "A person's sign-in is required",
            LibraryCallerError::Refused(refusal) => return refused(refusal),
            _ => return Self::library(StatusCode::INTERNAL_SERVER_ERROR, error.code(), error),
        };
        Self::Library {
            status: StatusCode::FORBIDDEN,
            code: error.code(),
            message: message.to_owned(),
            errors: Vec::new(),
        }
    }
}

impl From<WebApiError> for ProblemDetails {
    fn from(error: WebApiError) -> Self {
        let (status, code) = error.parts();
        let title = error.to_string();
        let errors = match error {
            WebApiError::Library { errors, .. } => errors,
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

impl IntoResponse for WebApiError {
    fn into_response(self) -> Response {
        let unauthorized = self.parts().0 == StatusCode::UNAUTHORIZED;
        let wait = match &self {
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
        if unauthorized {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        response
    }
}

fn refused(refusal: Refusal) -> WebApiError {
    let status = match refusal.kind {
        RefusalKind::Limit => StatusCode::PAYMENT_REQUIRED,
        RefusalKind::Rule => StatusCode::FORBIDDEN,
    };
    WebApiError::Library {
        status,
        code: refusal.code,
        message: refusal.sentence,
        errors: Vec::new(),
    }
}
