use std::error::Error;

use axum::Json;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use lorebay_core::{
    AgentFileError, AgentFileTextError, KnowledgeError, KnowledgeInputError, PageSizeError,
    PersonRequestError, SpaceError, TaskChangeError, TaskError, TaskTextError,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    IDEMPOTENCY_IN_PROGRESS, IDEMPOTENCY_KEY_EXPIRED, IDEMPOTENCY_KEY_REUSED, IdempotencyError,
    SERVER_TIMEOUT, VALIDATION_FAILED, validation_failed,
};
use lorebay_problem::{ABOUT_BLANK, ExitCodes, InvalidField, PROBLEM_JSON, ProblemDetails};
use lorebay_types::Surface;
use rmcp::model::CallToolResult;
use serde_json::{Value, json};

#[derive(Debug)]
pub(super) struct ToolError {
    code: String,
    message: String,
    errors: Vec<Value>,
    suggestion: Option<String>,
    notice: Option<String>,
}

impl ToolError {
    pub fn is_timeout(&self) -> bool {
        self.code == SERVER_TIMEOUT.code
    }

    pub fn repeats_notice(&self, notice: &str) -> bool {
        notice.is_empty() || self.message == notice || self.message.starts_with(notice)
    }

    pub fn with_notice(mut self, notice: String) -> Self {
        self.notice = Some(notice);
        self
    }

    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take()
    }

    pub fn timeout_notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn internal() -> Self {
        Self::operation("server.internal", "Internal Server Error".to_owned())
    }

    pub fn feature_unsupported(surface: Surface) -> Self {
        let problem = lorebay_http::feature_unsupported(surface.0);
        Self::operation(problem.code.code, problem.detail)
    }

    pub fn from_host(tool: &str, error: &anyhow::Error) -> Self {
        if let Some(error) = error.downcast_ref::<crate::McpToolFailure>() {
            return Self {
                code: error.code.clone(),
                message: error.detail.clone(),
                errors: problem_fields(&error.errors),
                suggestion: None,
                notice: error.notice.clone(),
            };
        }
        if let Some(error) = error.downcast_ref::<SpaceError>() {
            return Self::from_space(error);
        }
        if let Some(error) = error.downcast_ref::<lorebay_core::SpaceInputError>() {
            return Self::body_field(error.field(), error.field_code(), &error.to_string());
        }
        if let Some(error) = error.downcast_ref::<lorebay_core::CallerError>() {
            return Self::from_caller(error);
        }
        if is_database_timeout(error.as_ref()) {
            tracing::warn!(tool, %error, "MCP host tool failed");
            return Self::operation(SERVER_TIMEOUT.code, SERVER_TIMEOUT.title.to_owned());
        }
        tracing::error!(tool, error = ?error, "MCP host tool failed");
        Self::internal()
    }

    pub fn invalid_body() -> Self {
        Self::body_field(
            "body",
            "invalid",
            "Expected a JSON object with the required fields.",
        )
    }

    pub fn invalid_key(field: &str) -> Self {
        Self {
            code: VALIDATION_FAILED.code.into(),
            message: VALIDATION_FAILED.title.to_owned(),
            suggestion: None,
            notice: None,
            errors: vec![
                json!({"field":field, "code":"invalid", "message":format!("`{field}` must be a UUID.")}),
            ],
        }
    }

    pub fn validation_fields(errors: Vec<InvalidField>) -> Self {
        let mut problem = validation_failed(errors);
        if problem.errors.len() == 1 {
            problem.detail = problem.errors[0].detail.clone();
        }
        Self {
            code: problem.code.code.into(),
            message: problem.detail,
            errors: problem_fields(&problem.errors),
            suggestion: None,
            notice: None,
        }
    }

    pub fn body_field(field: &str, code: &str, message: &str) -> Self {
        Self::field("request.invalid_body", field, code, message)
    }

    pub fn body_fields(errors: Vec<Value>) -> Self {
        Self {
            code: "request.invalid_body".into(),
            message: "Bad Request".to_owned(),
            errors,
            suggestion: None,
            notice: None,
        }
    }

    pub fn query_field(field: &str, code: &str, message: &str) -> Self {
        Self::field("request.invalid_query", field, code, message)
    }

    pub fn task_text(field: &str, error: TaskTextError) -> Self {
        Self::body_field(field, task_text_code(&error), &error.to_string())
    }

    pub fn keyword(error: TaskTextError) -> Self {
        Self::field(
            "request.invalid_query",
            "keyword",
            task_text_code(&error),
            &error.to_string(),
        )
    }

    pub fn agent_file_text(field: &str, error: AgentFileTextError) -> Self {
        let code = match error {
            AgentFileTextError::Empty => "required",
            AgentFileTextError::TooManyBytes(_) | AgentFileTextError::TooManyCharacters(_) => {
                "too_long"
            }
            _ => "invalid",
        };
        Self::body_field(field, code, &error.to_string())
    }

    pub fn into_result(self) -> CallToolResult {
        let mut value = json!({"code": self.code, "message": self.message, "errors": self.errors});
        if let Some(suggestion) = self.suggestion {
            value["suggestion"] = json!(suggestion);
        }
        CallToolResult::structured_error(value)
    }

    fn field(problem: &'static str, field: &str, code: &str, message: &str) -> Self {
        Self {
            code: problem.into(),
            message: "Bad Request".to_owned(),
            suggestion: None,
            notice: None,
            errors: vec![json!({"field": field, "code": code, "message": message})],
        }
    }

    fn operation(code: impl Into<String>, message: String) -> Self {
        Self {
            code: code.into(),
            message,
            errors: Vec::new(),
            suggestion: None,
            notice: None,
        }
    }

    fn from_caller(error: &lorebay_core::CallerError) -> Self {
        let problem = error.problem();
        Self {
            code: problem.code.code.into(),
            message: problem.detail,
            errors: problem_fields(&problem.errors),
            suggestion: None,
            notice: None,
        }
    }

    fn from_space(error: &SpaceError) -> Self {
        match error {
            SpaceError::Caller(error)
            | SpaceError::Access(lorebay_core::SpaceAccessError::Caller(error))
            | SpaceError::Tenant(lorebay_core::TenantError::Caller(error)) => {
                Self::from_caller(error)
            }
            SpaceError::Input(error) => {
                Self::body_field(error.field(), error.field_code(), &error.to_string())
            }
            SpaceError::SlugTaken { suggestion, .. } => {
                let mut problem = Self::operation(error.code(), error.to_string());
                problem.suggestion = Some(suggestion.clone());
                problem
            }
            SpaceError::InvalidCursor => invalid_query("cursor"),
            SpaceError::InvalidPageSize(_) => invalid_query(PageSizeError::FIELD),
            error => Self::from_operation(error.code(), error),
        }
    }

    fn from_operation(code: &'static str, error: &(dyn Error + 'static)) -> Self {
        if code == "server.internal" {
            return Self::unexpected(error);
        }
        Self::operation(code, error.to_string())
    }

    fn unexpected(error: &(dyn Error + 'static)) -> Self {
        if is_database_timeout(error) {
            tracing::warn!(%error, "MCP operation failed");
            return Self::operation(SERVER_TIMEOUT.code, SERVER_TIMEOUT.title.to_owned());
        }
        tracing::error!(%error, "MCP operation failed");
        Self::internal()
    }
}

impl From<anyhow::Error> for ToolError {
    fn from(error: anyhow::Error) -> Self {
        Self::unexpected(error.as_ref())
    }
}

impl From<IdempotencyError> for ToolError {
    fn from(error: IdempotencyError) -> Self {
        let code = match error {
            IdempotencyError::InProgress => IDEMPOTENCY_IN_PROGRESS,
            IdempotencyError::KeyExpired => IDEMPOTENCY_KEY_EXPIRED,
            IdempotencyError::KeyReused => IDEMPOTENCY_KEY_REUSED,
            IdempotencyError::Database(_) | IdempotencyError::TooManyItems => {
                return Self::unexpected(&error);
            }
        };
        Self::operation(code.code, error.to_string())
    }
}

impl From<AgentFileError> for ToolError {
    fn from(error: AgentFileError) -> Self {
        if let Some(retry_after) = error.retry_after() {
            return Self::operation(
                "storage.keys_unavailable",
                format!(
                    "Couldn't open this file. Try again in a moment. Retry after {} seconds.",
                    retry_after.as_secs()
                ),
            );
        }
        match error {
            AgentFileError::PartChanged { received }
            | AgentFileError::StoreIncomplete { received } => Self::operation(
                error.code(),
                format!("{error}. The server holds {received} bytes."),
            ),
            AgentFileError::SentBelowReceived { received } => Self::body_field(
                "sent",
                "invalid",
                &format!("{error}. The server holds {received} bytes."),
            ),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<KnowledgeInputError> for ToolError {
    fn from(error: KnowledgeInputError) -> Self {
        Self::body_field(error.field(), "invalid", &error.to_string())
    }
}

impl From<KnowledgeError> for ToolError {
    fn from(error: KnowledgeError) -> Self {
        match error {
            KnowledgeError::Input(error) => error.into(),
            KnowledgeError::InvalidCursor => invalid_query("cursor"),
            KnowledgeError::InvalidPageSize(_) => invalid_query(PageSizeError::FIELD),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<PersonRequestError> for ToolError {
    fn from(error: PersonRequestError) -> Self {
        match error {
            PersonRequestError::Input(error) => error.into(),
            PersonRequestError::Knowledge(error) => error.into(),
            PersonRequestError::InvalidCursor => invalid_query("cursor"),
            PersonRequestError::InvalidFilter => invalid_query("keyword"),
            PersonRequestError::InvalidPageSize(_) => invalid_query(PageSizeError::FIELD),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<SpaceError> for ToolError {
    fn from(error: SpaceError) -> Self {
        Self::from_space(&error)
    }
}

impl From<TaskError> for ToolError {
    fn from(error: TaskError) -> Self {
        match error {
            TaskError::Filter(error) => {
                Self::query_field(error.field(), "invalid", &error.to_string())
            }
            TaskError::InvalidCursor => invalid_query("cursor"),
            TaskError::InvalidPageSize(_) => invalid_query(PageSizeError::FIELD),
            TaskError::NoChanges(error) => error.into(),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<TaskChangeError> for ToolError {
    fn from(error: TaskChangeError) -> Self {
        Self::body_field(
            TaskChangeError::FIELD,
            TaskChangeError::FIELD_CODE,
            &error.to_string(),
        )
    }
}

pub(super) fn not_found_response() -> Response {
    problem_response(404, "Not found", "not_found.generic")
}

pub(super) fn timeout_notice_response(host: &str, notice: String) -> Response {
    let mut problem = lorebay_http::server_timeout();
    lorebay_http::fill_server_problem_detail(&mut problem, host);
    lorebay_http::prepend_problem_notice(&mut problem, &notice);
    let body = problem.document(ExitCodes::Include);
    let headers = [
        (header::CONTENT_TYPE, PROBLEM_JSON),
        (header::RETRY_AFTER, "1"),
    ];
    (StatusCode::SERVICE_UNAVAILABLE, headers, Json(body)).into_response()
}

pub(super) fn timeout_response() -> Response {
    let mut response = problem_response(
        SERVER_TIMEOUT.status,
        SERVER_TIMEOUT.title,
        SERVER_TIMEOUT.code,
    );
    response
        .headers_mut()
        .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
    response
}

fn problem_response(status: u16, title: &str, code: &'static str) -> Response {
    ProblemDetails::builder()
        .problem_type(ABOUT_BLANK)
        .title(title)
        .status(status)
        .code(code)
        .errors(Vec::new())
        .build()
        .into_response()
}

pub(super) fn invalid_query(field: &str) -> ToolError {
    ToolError::query_field(field, PageSizeError::FIELD_CODE, &PageSizeError.to_string())
}

fn task_text_code(error: &TaskTextError) -> &'static str {
    match error {
        TaskTextError::Empty => "required",
        TaskTextError::TooLong(_) => "too_long",
        _ => "invalid",
    }
}

fn problem_fields(errors: &[lorebay_problem::InvalidField]) -> Vec<Value> {
    errors
        .iter()
        .map(|error| json!({"field":error.field,"code":error.code,"detail":error.detail}))
        .collect()
}
