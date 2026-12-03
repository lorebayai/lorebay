use crate::server::ServerState;
use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::http::StatusCode;

pub(crate) use auth::bearer;
pub(crate) use lorebay_http::{Envelope, ListQuery, Meta};
pub(crate) use lorebay_problem::{FieldError, ProblemDetails};
pub(crate) use pagination::*;
pub(crate) use problem::*;

pub(crate) fn router() -> Router<ServerState> {
    v1::router().fallback(not_found)
}

pub(crate) async fn not_found(body: Result<Bytes, BytesRejection>) -> ApiError {
    match body {
        Ok(_) => ApiError::NotFound,
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => ApiError::PayloadTooLarge,
        Err(error) if error.status().is_client_error() => ApiError::InvalidBody(vec![
            FieldError::builder()
                .field("body")
                .code("invalid")
                .message("Could not read request body.")
                .build(),
        ]),
        Err(error) => {
            tracing::error!(%error, "could not read request body");
            ApiError::Internal
        }
    }
}

mod auth;
mod pagination;
mod problem;
mod v1;
