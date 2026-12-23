use std::time::Duration;

use axum::Json;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use lorebay_http::{ProblemResponse, server_internal};
use lorebay_problem::{ErrorCode, ExitCodes, PROBLEM_JSON, Problem, ProblemDocument};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::runtime::JobError;
use crate::wire::{
    REASON_FAILED, RENDER_BUSY_CODE, RENDER_SOURCE_FAILED_CODE, RENDER_UNAVAILABLE_CODE,
    RENDER_UNRENDERABLE_CODE,
};

pub(crate) const RENDER_BUSY: ErrorCode = ErrorCode {
    code: RENDER_BUSY_CODE,
    status: 503,
    title: "Every sandbox is busy",
    exit_code: 8,
};
pub(crate) const RENDER_SOURCE_FAILED: ErrorCode = ErrorCode {
    code: RENDER_SOURCE_FAILED_CODE,
    status: 502,
    title: "Render source failed",
    exit_code: 8,
};
pub(crate) const RENDER_UNAVAILABLE: ErrorCode = ErrorCode {
    code: RENDER_UNAVAILABLE_CODE,
    status: 503,
    title: "Sandbox can't start",
    exit_code: 8,
};
pub(crate) const RENDER_UNRENDERABLE: ErrorCode = ErrorCode {
    code: RENDER_UNRENDERABLE_CODE,
    status: 422,
    title: "File can't be rendered",
    exit_code: 8,
};

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(crate) struct UnrenderableProblem {
    #[serde(flatten)]
    problem: ProblemDocument,
    #[schema(required = false)]
    reason: &'static str,
}

pub(crate) fn render_problem(error: JobError) -> Response {
    match error {
        JobError::Busy | JobError::ShuttingDown => shared_problem(
            RENDER_BUSY,
            "Every sandbox is busy. Try again in a second.",
            Some(RETRY_AFTER),
        ),
        JobError::NoSandbox(_) => shared_problem(
            RENDER_UNAVAILABLE,
            "The renderer can't start a sandbox. Try again in a minute.",
            Some(UNAVAILABLE_RETRY_AFTER),
        ),
        JobError::Source(_) => shared_problem(
            RENDER_SOURCE_FAILED,
            "The render source didn't give the version's bytes.",
            None,
        ),
        JobError::PasswordProtected => unrenderable(REASON_PASSWORD_PROTECTED),
        JobError::Cut(_) => unrenderable(REASON_FAILED),
        JobError::Sandbox(_) => ProblemResponse::from(server_internal()).into_response(),
        JobError::TextChanged => unrenderable(REASON_TEXT_CHANGED),
    }
}

const REASON_PASSWORD_PROTECTED: &str = "password_protected";
const REASON_TEXT_CHANGED: &str = "text_changed";
const RETRY_AFTER: Duration = Duration::from_secs(1);
const UNAVAILABLE_RETRY_AFTER: Duration = Duration::from_secs(60);

fn shared_problem(
    code: ErrorCode,
    detail: &'static str,
    retry_after: Option<Duration>,
) -> Response {
    ProblemResponse::from(
        Problem::builder()
            .code(code)
            .detail(detail)
            .retry_after(retry_after)
            .build(),
    )
    .into_response()
}

fn unrenderable(reason: &'static str) -> Response {
    let problem = Problem::builder()
        .code(RENDER_UNRENDERABLE)
        .detail("This file can't be rendered.")
        .build();
    let body = UnrenderableProblem {
        problem: problem.document(ExitCodes::Omit),
        reason,
    };
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        [(CONTENT_TYPE, PROBLEM_JSON)],
        Json(body),
    )
        .into_response()
}
