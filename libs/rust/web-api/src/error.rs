use std::error::Error as StdError;

use axum::response::{IntoResponse, Response};
use lorebay_core::{CallerError as LibraryCallerError, TenantError};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    ProblemResponse, SERVER_TIMEOUT, record_server_error, server_internal, server_timeout,
};
use thiserror::Error;

use crate::problems::ApiProblem;

/// Renders problem documents with WWW-Authenticate: Bearer on 401 and Retry-After: 1 on database-timeout 503.
#[derive(Debug, Error)]
pub enum WebApiError {
    #[error("Internal error")]
    Internal,
    #[error("Library refusal")]
    Library(ProblemResponse),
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
            record_server_error(operation, error);
            Self::Internal
        }
    }
}

impl From<TenantError> for WebApiError {
    fn from(error: TenantError) -> Self {
        Self::Library(ApiProblem::from(error).into_response_inner())
    }
}

impl From<LibraryCallerError> for WebApiError {
    fn from(error: LibraryCallerError) -> Self {
        Self::Library(ApiProblem::from(error).into_response_inner())
    }
}

impl IntoResponse for WebApiError {
    fn into_response(self) -> Response {
        match self {
            Self::Internal => ApiProblem::from(server_internal()).into_response(),
            Self::Library(problem) => ApiProblem::from(problem).into_response(),
            Self::Timeout => ApiProblem::from(server_timeout()).into_response(),
            Self::Unauthorized => ApiProblem::unauthorized().into_response(),
        }
    }
}
