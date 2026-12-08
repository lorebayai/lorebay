use axum::Json;
use axum::body::Bytes;
use axum::extract::OriginalUri;
use axum::extract::rejection::BytesRejection;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Method, StatusCode};
use axum::response::{IntoResponse, Response};
use lorebay_http::{NOT_FOUND_GENERIC, ProblemResponse, method_not_allowed as method_problem};
use lorebay_problem::{ABOUT_BLANK, ExitCodes, FieldError, PROBLEM_JSON, Problem, ProblemDetails};

pub(crate) async fn not_found(body: Result<Bytes, BytesRejection>) -> Response {
    match body {
        Ok(_) => ProblemResponse::from(
            Problem::builder()
                .code(NOT_FOUND_GENERIC)
                .detail("The path doesn't exist or you don't have access.")
                .build(),
        )
        .into_response(),
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request.body_too_large",
            Vec::new(),
        )
        .into_response(),
        Err(error) if error.status().is_client_error() => problem(
            StatusCode::BAD_REQUEST,
            "request.invalid_body",
            vec![
                FieldError::builder()
                    .field("body")
                    .code("invalid")
                    .message("Could not read request body.")
                    .build(),
            ],
        )
        .into_response(),
        Err(error) => {
            tracing::error!(%error, "could not read request body");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server.internal",
                Vec::new(),
            )
            .into_response()
        }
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

pub(crate) fn unavailable() -> ProblemDetails {
    problem(
        StatusCode::SERVICE_UNAVAILABLE,
        "server.not_ready",
        Vec::new(),
    )
}

fn problem(status: StatusCode, code: &'static str, errors: Vec<FieldError>) -> ProblemDetails {
    ProblemDetails::builder()
        .problem_type(ABOUT_BLANK)
        .title(status.canonical_reason().unwrap_or("Internal Server Error"))
        .status(status.as_u16())
        .code(code)
        .errors(errors)
        .build()
}
