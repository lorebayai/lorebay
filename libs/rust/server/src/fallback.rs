use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, OriginalUri, Request};
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use lorebay_http::{
    HttpLimits, NOT_FOUND_GENERIC, ProblemResponse, malformed,
    method_not_allowed as method_problem, payload_too_large, with_deadlines,
};
use lorebay_messages::message;
use lorebay_problem::{ErrorCode, Problem};

use crate::messages;

const SERVER_NOT_READY: ErrorCode = ErrorCode {
    code: "server.not_ready",
    status: 503,
    title: "Service Unavailable",
    exit_code: 8,
};

pub(crate) async fn not_found(request: Request) -> Response {
    with_deadlines(request, read_unknown).await
}

async fn read_unknown(mut request: Request) -> Response {
    let limit = HttpLimits::of(request.extensions()).proxy_body;
    DefaultBodyLimit::max(limit).apply(&mut request);
    match Bytes::from_request(request, &()).await {
        Ok(_) => ProblemResponse::from(
            Problem::builder()
                .code(NOT_FOUND_GENERIC)
                .detail(message!(messages, "server-not-found-path"))
                .build(),
        )
        .into_response(),
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            ProblemResponse::from(payload_too_large(limit)).into_response()
        }
        Err(_) => ProblemResponse::from(malformed()).into_response(),
    }
}

pub(crate) async fn method_not_allowed(
    OriginalUri(uri): OriginalUri,
    method: Method,
) -> ProblemResponse {
    method_problem(uri.path(), &method).into()
}

pub(crate) fn unavailable() -> ProblemResponse {
    Problem::builder()
        .code(SERVER_NOT_READY)
        .detail(message!(messages, "server-not-ready"))
        .build()
        .into()
}
