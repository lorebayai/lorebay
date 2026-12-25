use std::time::Duration;

use axum::response::{IntoResponse, Response};
use lorebay_http::{ProblemResponse, server_internal};
use lorebay_messages::{Message, message};
use lorebay_problem::{ErrorCode, Problem, ProblemDocument};
use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use crate::messages;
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

pub(crate) fn render_problem(error: JobError, busy_retry_after: Duration) -> Response {
    match error {
        JobError::Busy | JobError::ShuttingDown => shared_problem(
            RENDER_BUSY,
            message!(messages, "render-busy"),
            Some(busy_retry_after),
        ),
        JobError::NoSandbox(_) => shared_problem(
            RENDER_UNAVAILABLE,
            message!(messages, "render-unavailable"),
            Some(UNAVAILABLE_RETRY_AFTER),
        ),
        JobError::Source(_) => shared_problem(
            RENDER_SOURCE_FAILED,
            message!(messages, "render-source-failed"),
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
// Fixed: Lorebay's server waits its own minute, whatever a renderer that is down asks for.
const UNAVAILABLE_RETRY_AFTER: Duration = Duration::from_secs(60);

fn shared_problem(code: ErrorCode, detail: Message, retry_after: Option<Duration>) -> Response {
    ProblemResponse::from(
        Problem::builder()
            .code(code)
            .detail(detail)
            .retry_after(retry_after)
            .build(),
    )
    .into_response()
}

pub(crate) fn unrenderable(reason: &'static str) -> Response {
    ProblemResponse::from(
        Problem::builder()
            .code(RENDER_UNRENDERABLE)
            .detail(message!(messages, "render-unrenderable"))
            .reason(Some(reason.into()))
            .build(),
    )
    .into_response()
}
