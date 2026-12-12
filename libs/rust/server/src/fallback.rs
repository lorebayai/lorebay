use axum::Json;
use axum::body::Bytes;
use axum::extract::{DefaultBodyLimit, FromRequest, OriginalUri, Request};
use axum::http::header::{CONTENT_TYPE, RETRY_AFTER};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use lorebay_http::{
    NOT_FOUND_GENERIC, ProblemResponse, malformed, method_not_allowed as method_problem,
    payload_too_large,
};
use lorebay_problem::{ErrorCode, ExitCodes, PROBLEM_JSON, Problem};

// Keep the unknown-path fallback coupled to Axum's 2 MiB default Bytes limit.
const FALLBACK_BODY_LIMIT: usize = 2 * 1024 * 1024;
const SERVER_NOT_READY_DETAIL: &str = "This Lorebay server isn't ready. Try again in a moment.";
const SERVER_NOT_READY: ErrorCode = ErrorCode {
    code: "server.not_ready",
    status: 503,
    title: "Service Unavailable",
    exit_code: 8,
};

pub(crate) async fn not_found(mut request: Request) -> Response {
    DefaultBodyLimit::max(FALLBACK_BODY_LIMIT).apply(&mut request);
    match Bytes::from_request(request, &()).await {
        Ok(_) => ProblemResponse::from(
            Problem::builder()
                .code(NOT_FOUND_GENERIC)
                .detail("The path doesn't exist or you don't have access.")
                .build(),
        )
        .into_response(),
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => {
            ProblemResponse::from(payload_too_large(FALLBACK_BODY_LIMIT)).into_response()
        }
        Err(_) => ProblemResponse::from(malformed()).into_response(),
    }
}

pub(crate) async fn method_not_allowed(OriginalUri(uri): OriginalUri, method: Method) -> Response {
    let problem = method_problem(uri.path(), &method);
    (
        StatusCode::METHOD_NOT_ALLOWED,
        [(CONTENT_TYPE, PROBLEM_JSON)],
        Json(problem.document(ExitCodes::Include)),
    )
        .into_response()
}

pub(crate) fn unavailable() -> Response {
    let problem = Problem::builder()
        .code(SERVER_NOT_READY)
        .detail(SERVER_NOT_READY_DETAIL)
        .build();
    (
        StatusCode::SERVICE_UNAVAILABLE,
        [
            (CONTENT_TYPE, HeaderValue::from_static(PROBLEM_JSON)),
            (RETRY_AFTER, HeaderValue::from_static("1")),
        ],
        Json(problem.document(ExitCodes::Include)),
    )
        .into_response()
}
