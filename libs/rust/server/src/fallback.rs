use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::http::StatusCode;
use lorebay_problem::{ABOUT_BLANK, FieldError, ProblemDetails};

pub(crate) async fn not_found(body: Result<Bytes, BytesRejection>) -> ProblemDetails {
    match body {
        Ok(_) => problem(StatusCode::NOT_FOUND, "http.not_found", Vec::new()),
        Err(error) if error.status() == StatusCode::PAYLOAD_TOO_LARGE => problem(
            StatusCode::PAYLOAD_TOO_LARGE,
            "request.body_too_large",
            Vec::new(),
        ),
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
        ),
        Err(error) => {
            tracing::error!(%error, "could not read request body");
            problem(
                StatusCode::INTERNAL_SERVER_ERROR,
                "server.internal",
                Vec::new(),
            )
        }
    }
}

pub(crate) async fn method_not_allowed() -> ProblemDetails {
    problem(
        StatusCode::METHOD_NOT_ALLOWED,
        "http.method_not_allowed",
        Vec::new(),
    )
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
