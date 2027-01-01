use std::error::Error;

use axum::response::{IntoResponse, Response};
use lorebay_core::{
    AgentFileError, AgentFileTextError, AgentMembershipError, CheckpointStepsError, DeliveryError,
    KnowledgeError, KnowledgeInputError, LINK_NOT_FOUND_DETAIL, LinkReadError, PersonError,
    PersonRequestError, PersonalContextError, RemovedTextItem, SpaceAccessError, SpaceError,
    SpaceMemberError, TaskAccessError, TaskChangeError, TaskError, TaskTextError, TenantError,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    IDEMPOTENCY_IN_PROGRESS, IDEMPOTENCY_KEY_EXPIRED, IDEMPOTENCY_KEY_REUSED,
    IDEMPOTENCY_NOT_RECORDED, IdempotencyError, NOT_FOUND_GENERIC, ProblemNotice, ProblemResponse,
    SERVER_INTERNAL, SERVER_TIMEOUT, server_timeout, validation_failed,
};
use lorebay_messages::{Message, message};
use lorebay_problem::{InvalidField, InvalidFieldDocument, PreviewItem, Problem};
use lorebay_types::Surface;
use rmcp::model::CallToolResult;
use serde_json::{Value, json};
use typed_builder::TypedBuilder;

use crate::messages;

#[derive(Debug)]
pub(super) struct ToolError {
    code: Box<str>,
    detail: Box<str>,
    errors: Box<[InvalidFieldDocument]>,
    removed: Box<[RemovedTextItem]>,
    suggestion: Option<Box<str>>,
    notice: Option<Box<str>>,
    reason: Option<Box<str>>,
    context: Box<ToolErrorContext>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct ToolErrorContext {
    preview: Option<Vec<PreviewItem>>,
    retry_at: Option<lorebay_http::ApiTime>,
}

impl ToolError {
    pub fn is_timeout(&self) -> bool {
        self.code.as_ref() == SERVER_TIMEOUT.code
    }

    pub fn repeats_notice(&self, notice: &str) -> bool {
        notice.is_empty() || self.detail.as_ref() == notice || self.detail.starts_with(notice)
    }

    pub fn with_notice(mut self, notice: String) -> Self {
        self.notice = Some(notice.into_boxed_str());
        self
    }

    pub fn take_notice(&mut self) -> Option<String> {
        self.notice.take().map(Into::into)
    }

    pub fn timeout_notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    pub fn internal() -> Self {
        Self::operation("server.internal", "Internal Server Error".to_owned())
    }

    pub fn feature_unsupported(surface: Surface) -> Self {
        let problem = lorebay_http::feature_unsupported(surface.0);
        Self::operation(problem.code.code, problem.detail.english())
    }

    pub fn from_host(tool: &str, error: &anyhow::Error) -> Self {
        if let Some(error) = error.downcast_ref::<crate::McpToolFailure>() {
            return Self {
                code: error.code.clone().into_boxed_str(),
                detail: error.detail.clone().into_boxed_str(),
                errors: error.errors.clone().into_boxed_slice(),
                removed: Box::default(),
                suggestion: error.suggestion.clone().map(String::into_boxed_str),
                notice: error.notice.clone().map(String::into_boxed_str),
                reason: error.reason.clone().map(String::into_boxed_str),
                context: Box::new(ToolErrorContext {
                    preview: None,
                    retry_at: None,
                }),
            };
        }
        if let Some(error) = error.downcast_ref::<SpaceError>() {
            return Self::from_space(error);
        }
        if let Some(error) = error.downcast_ref::<lorebay_core::SpaceInputError>() {
            return Self::validation_field(error.field(), error.field_code(), &error.to_string());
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
        Self::validation_field("body", "invalid", "`body` must be a JSON object.")
    }

    pub fn invalid_key(field: &str) -> Self {
        Self::validation_field(field, "invalid", &format!("`{field}` must be a UUID."))
    }

    pub fn invalid_limit(largest: u16) -> Self {
        let detail = format!("`limit` must be an integer from 1 to {largest}.");
        Self::validation_field("limit", "invalid", &detail)
    }

    pub fn invalid_cursor() -> Self {
        Self::validation_field("cursor", "invalid", "Send a cursor this list returned.")
    }

    pub fn missing_target(kind: lorebay_core::TargetKind) -> Self {
        let detail = match kind {
            lorebay_core::TargetKind::File => "This file doesn't exist or you don't have access.",
            lorebay_core::TargetKind::Goal => "This goal doesn't exist or you don't have access.",
            lorebay_core::TargetKind::KnowledgeEntry => {
                "This knowledge entry doesn't exist or you don't have access."
            }
            lorebay_core::TargetKind::KnowledgeProposal => {
                "This proposal doesn't exist or you don't have access."
            }
            lorebay_core::TargetKind::Request => {
                "This request doesn't exist or you don't have access."
            }
            lorebay_core::TargetKind::Suggestion => {
                "This suggestion doesn't exist or you don't have access."
            }
            lorebay_core::TargetKind::Task => "This task doesn't exist or you don't have access.",
        };
        Self::operation(NOT_FOUND_GENERIC.code, detail.to_owned())
    }

    pub fn link_not_found() -> Self {
        Self::operation(NOT_FOUND_GENERIC.code, LINK_NOT_FOUND_DETAIL.to_owned())
    }

    pub fn link_error(code: &str, error: anyhow::Error) -> Self {
        if code == SERVER_INTERNAL.code {
            Self::link_internal(error)
        } else {
            Self::link_not_found()
        }
    }

    pub(crate) fn link_internal(error: anyhow::Error) -> Self {
        if is_database_timeout(error.as_ref()) {
            tracing::warn!(%error, "MCP link read timed out");
            Self::operation(SERVER_TIMEOUT.code, SERVER_TIMEOUT.title.to_owned())
        } else {
            tracing::error!(error = ?error, "MCP link read failed");
            Self::internal()
        }
    }

    pub fn from_space_error(error: &SpaceAccessError) -> Self {
        Self::from_space_access(error)
    }

    pub fn with_space_settings_guidance(mut self, operation: Option<&str>) -> Self {
        self.detail = match (self.code.as_ref(), operation) {
            ("space.archived" | "caller.person_only", Some("delete_space")) => {
                "Ask a space Owner to delete the space in Settings while it is archived.".into()
            }
            ("caller.person_only", Some("restore_space")) => {
                "Ask a space Owner to restore the space in Settings.".into()
            }
            _ => self.detail,
        };
        self
    }

    pub fn validation_fields(errors: Vec<InvalidField>) -> Self {
        let problem = validation_failed(errors);
        Self {
            code: problem.code.code.into(),
            detail: problem.detail.english().into_boxed_str(),
            errors: problem.errors.iter().map(InvalidField::english).collect(),
            removed: Box::default(),
            suggestion: None,
            notice: None,
            reason: None,
            context: Box::new(ToolErrorContext {
                preview: None,
                retry_at: None,
            }),
        }
    }

    pub fn validation_field(field: &str, code: &str, detail: &str) -> Self {
        Self::validation_fields(vec![
            InvalidField::builder()
                .field(field)
                .code(code)
                .detail(agent_only(detail))
                .build(),
        ])
    }

    pub fn task_text(field: &str, error: TaskTextError) -> Self {
        Self::validation_field(field, task_text_code(&error), &error.to_string())
    }

    pub fn agent_file_text(field: &str, error: AgentFileTextError) -> Self {
        let code = match error {
            AgentFileTextError::Empty => "required",
            AgentFileTextError::TooManyBytes(_) | AgentFileTextError::TooManyCharacters(_) => {
                "too_long"
            }
            _ => "invalid",
        };
        Self::validation_field(field, code, &error.to_string())
    }

    pub fn into_result(self) -> CallToolResult {
        let mut value = json!({"code": self.code, "detail": self.detail, "errors": problem_fields(&self.errors)});
        if !self.removed.is_empty() {
            value["removed"] = json!(self.removed);
        }
        if let Some(suggestion) = self.suggestion {
            value["suggestion"] = json!(suggestion);
        }
        if let Some(reason) = self.reason {
            value["reason"] = json!(reason);
        }
        if let Some(retry_at) = self.context.retry_at {
            value["retry_at"] = json!(retry_at);
        }
        if let Some(preview) = self.context.preview {
            let preview: Vec<_> = preview.iter().map(PreviewItem::english).collect();
            value["preview"] = json!(preview);
        }
        CallToolResult::structured_error(value)
    }

    fn operation(code: impl Into<Box<str>>, detail: String) -> Self {
        Self {
            code: code.into(),
            detail: detail.into_boxed_str(),
            errors: Box::default(),
            removed: Box::default(),
            suggestion: None,
            notice: None,
            reason: None,
            context: Box::new(ToolErrorContext {
                preview: None,
                retry_at: None,
            }),
        }
    }

    fn from_caller(error: &lorebay_core::CallerError) -> Self {
        Self::from_problem(error.problem())
    }

    fn from_problem(problem: Problem) -> Self {
        Self {
            code: problem.code.code.into(),
            detail: problem.detail.english().into_boxed_str(),
            errors: problem.errors.iter().map(InvalidField::english).collect(),
            removed: Box::default(),
            suggestion: problem
                .suggestion
                .map(|value| value.english().into_boxed_str()),
            notice: None,
            reason: problem.reason,
            context: Box::new(ToolErrorContext {
                retry_at: None,
                preview: problem.preview,
            }),
        }
    }

    fn from_tenant(error: &TenantError) -> Self {
        match error {
            TenantError::Caller(error) => Self::from_caller(error),
            TenantError::NotFound => Self::operation(
                NOT_FOUND_GENERIC.code,
                "This namespace doesn't exist or you don't have access.".into(),
            ),
            error => Self::from_operation(error.code(), error),
        }
    }

    fn from_space_access(error: &SpaceAccessError) -> Self {
        match error {
            SpaceAccessError::Caller(error) => Self::from_caller(error),
            SpaceAccessError::Held { .. } => error
                .problem()
                .map_or_else(Self::internal, Self::from_problem),
            SpaceAccessError::Tenant(error) => Self::from_tenant(error),
            error => Self::from_operation(error.code(), error),
        }
    }

    fn from_space(error: &SpaceError) -> Self {
        match error {
            SpaceError::Caller(error) => Self::from_caller(error),
            SpaceError::Access(error) => Self::from_space_access(error),
            SpaceError::Tenant(error) => Self::from_tenant(error),
            SpaceError::Input(error) => {
                Self::validation_field(error.field(), error.field_code(), &error.to_string())
            }
            SpaceError::SlugTaken { suggestion, .. } => {
                let mut problem = Self::operation(error.code(), error.to_string());
                problem.suggestion = Some(suggestion.clone().into_boxed_str());
                problem
            }
            SpaceError::KeywordTooLong(_) => {
                Self::validation_field("q", "invalid", &error.to_string())
            }
            SpaceError::InvalidCursor => Self::invalid_cursor(),
            SpaceError::InvalidPageSize(error) => Self::invalid_limit(error.largest),
            error => Self::from_operation(error.code(), error),
        }
    }

    fn from_operation(code: &'static str, error: &(dyn Error + 'static)) -> Self {
        if code == "server.internal" {
            return Self::unexpected(error);
        }
        if code.ends_with(".not_found") || code.ends_with("_not_found") {
            return Self::operation(NOT_FOUND_GENERIC.code, not_found_detail(code, error));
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

impl From<PersonError> for ToolError {
    fn from(error: PersonError) -> Self {
        match &error {
            PersonError::Access(error) => Self::from_space_access(error),
            PersonError::Caller(error) => Self::from_caller(error),
            PersonError::Tenant(error) => Self::from_tenant(error),
            PersonError::InvalidCursor => Self::invalid_cursor(),
            PersonError::InvalidPageSize(error) => Self::invalid_limit(error.largest),
            PersonError::InvalidFilter { field, detail } => {
                Self::validation_field(field, "invalid", &detail.english())
            }
            error => Self::from_operation(error.code(), error),
        }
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
            IdempotencyError::KeyExpired(_) => IDEMPOTENCY_KEY_EXPIRED,
            IdempotencyError::KeyReused => IDEMPOTENCY_KEY_REUSED,
            IdempotencyError::NotRecorded => IDEMPOTENCY_NOT_RECORDED,
            IdempotencyError::Database(_) | IdempotencyError::TooManyItems => {
                return Self::unexpected(&error);
            }
        };
        Self::operation(code.code, error.to_string())
    }
}

impl From<Problem> for ToolError {
    fn from(problem: Problem) -> Self {
        Self::from_problem(problem)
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
            AgentFileError::Access(TaskAccessError::Space(
                error @ SpaceAccessError::Held { .. },
            )) => Self::from_space_access(&error),
            AgentFileError::InProgress => IdempotencyError::InProgress.into(),
            AgentFileError::InvalidCapture { .. } => {
                Self::validation_field("capture", "invalid", &error.to_string())
            }
            AgentFileError::InvalidCursor => Self::invalid_cursor(),
            AgentFileError::Text { field, error } => Self::agent_file_text(field, error),
            AgentFileError::PartChanged { received }
            | AgentFileError::StoreIncomplete { received } => Self::operation(
                error.code(),
                format!("{error}. The server holds {received} bytes."),
            ),
            AgentFileError::SentBelowReceived { received } => Self::validation_field(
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
        Self::validation_field(error.field(), "invalid", &error.to_string())
    }
}

impl From<KnowledgeError> for ToolError {
    fn from(error: KnowledgeError) -> Self {
        match error {
            KnowledgeError::Access(error @ SpaceAccessError::Held { .. }) => {
                Self::from_space_access(&error)
            }
            KnowledgeError::Input(error) => error.into(),
            KnowledgeError::InvalidFilter | KnowledgeError::KeywordTooLong(_) => {
                Self::validation_field("keyword", "invalid", &error.to_string())
            }
            KnowledgeError::InvalidInput {
                field,
                code,
                detail,
            } => Self::validation_field(field, code, &detail.english()),
            KnowledgeError::InvalidCursor => Self::invalid_cursor(),
            KnowledgeError::InvalidPageSize(error) => Self::invalid_limit(error.largest),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<PersonRequestError> for ToolError {
    fn from(error: PersonRequestError) -> Self {
        match error {
            error @ (PersonRequestError::ConfirmRequired { .. }
            | PersonRequestError::PreviewChanged { .. }) => error
                .problem()
                .map_or_else(Self::internal, Self::from_problem),
            error @ PersonRequestError::OwnParty { .. } => {
                Self::operation("access.role_not_allowed", error.to_string())
            }
            PersonRequestError::Access(error @ SpaceAccessError::Held { .. }) => {
                Self::from_space_access(&error)
            }
            PersonRequestError::AgentFile(error) => error.into(),
            PersonRequestError::Problem(problem) => Self::from_problem(*problem),
            PersonRequestError::StalePlan => Self::from_problem(server_timeout()),
            PersonRequestError::Task(TaskAccessError::Space(
                error @ SpaceAccessError::Held { .. },
            )) => Self::from_space_access(&error),
            PersonRequestError::InvalidHash => {
                Self::validation_field("hash", "invalid", &error.to_string())
            }
            PersonRequestError::InvalidDuplicateOf => {
                Self::validation_field("duplicate_of", "invalid", &error.to_string())
            }
            PersonRequestError::InvalidReason(_) => {
                Self::validation_field("text", "invalid", &error.to_string())
            }
            PersonRequestError::InvalidOptionLabel { index } => Self::validation_field(
                &format!("options[{index}].label"),
                "invalid",
                &error.to_string(),
            ),
            PersonRequestError::TooManyCharacters { field, .. } => {
                Self::validation_field(field, "too_long", &error.to_string())
            }
            PersonRequestError::Validation { field, ref detail } => {
                Self::validation_field(field, "invalid", &detail.english())
            }
            PersonRequestError::BrowserOnly => {
                Self::operation(lorebay_http::CALLER_BROWSER_ONLY.code, error.to_string())
            }
            PersonRequestError::Input(error) => error.into(),
            PersonRequestError::Space(error) => error.into(),
            PersonRequestError::Member(error) => error.into(),
            PersonRequestError::InvalidProposal => {
                Self::validation_field("proposal_id", "invalid", &error.to_string())
            }
            PersonRequestError::Knowledge(error) => error.into(),
            PersonRequestError::InvalidCursor => Self::invalid_cursor(),
            PersonRequestError::AmbiguousKey => Self::validation_field(
                "request_id",
                "ambiguous",
                "More than one space has this request key. Pass the request ID.",
            ),
            PersonRequestError::InvalidFilter | PersonRequestError::KeywordTooLong(_) => {
                Self::validation_field("keyword", "invalid", &error.to_string())
            }
            PersonRequestError::InvalidPageSize(error) => Self::invalid_limit(error.largest),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<LinkReadError> for ToolError {
    fn from(error: LinkReadError) -> Self {
        match error {
            LinkReadError::NotFound => Self::link_not_found(),
            LinkReadError::Internal(error) => Self::link_internal(error),
        }
    }
}

impl From<SpaceError> for ToolError {
    fn from(error: SpaceError) -> Self {
        Self::from_space(&error)
    }
}

impl From<SpaceMemberError> for ToolError {
    fn from(error: SpaceMemberError) -> Self {
        match error {
            SpaceMemberError::Caller(error) => Self::from_caller(&error),
            SpaceMemberError::Access(error) => Self::from_space_access(&error),
            SpaceMemberError::NotFound => Self::operation(
                NOT_FOUND_GENERIC.code,
                "This member doesn't exist or you don't have access.".to_owned(),
            ),
            SpaceMemberError::KeywordTooLong(_) => {
                Self::validation_field("q", "invalid", &error.to_string())
            }
            SpaceMemberError::InvalidCursor => Self::invalid_cursor(),
            SpaceMemberError::InvalidPageSize(error) => Self::invalid_limit(error.largest),
            SpaceMemberError::InvalidInput {
                field,
                code,
                detail,
            } => Self::validation_field(field, code, &detail.english()),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<TaskError> for ToolError {
    fn from(error: TaskError) -> Self {
        match error {
            TaskError::Goal(error) => error.into(),
            TaskError::CheckpointTooLong { .. } => {
                Self::validation_field("body", "too_long", &error.to_string())
            }
            TaskError::ResultSectionTooLong { section, .. } => {
                Self::validation_field(section.field_name(), "too_long", &error.to_string())
            }
            TaskError::Filter(error) => {
                Self::validation_field(error.field(), "invalid", &error.to_string())
            }
            TaskError::Access(TaskAccessError::Space(error @ SpaceAccessError::Held { .. })) => {
                Self::from_space_access(&error)
            }
            TaskError::Caller(error) => Self::from_caller(&error),
            TaskError::InvalidCursor => Self::invalid_cursor(),
            TaskError::InvalidPageSize(error) => Self::invalid_limit(error.largest),
            TaskError::NoChanges(error) => error.into(),
            TaskError::Text { field, error } => Self::task_text(field, error),
            TaskError::Validation {
                field,
                code,
                detail,
            } => {
                let field = if field == "goal" { "goal_id" } else { field };
                Self::validation_field(field, code, &detail.english())
            }
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<TaskChangeError> for ToolError {
    fn from(error: TaskChangeError) -> Self {
        Self::validation_field(
            TaskChangeError::FIELD,
            TaskChangeError::FIELD_CODE,
            &error.to_string(),
        )
    }
}

/// A sentence only an agent reads, which stays English.
pub(crate) fn agent_only(sentence: impl Into<String>) -> Message {
    #[expect(clippy::disallowed_methods, reason = "agent-only text stays English")]
    Message::verbatim(sentence.into())
}

pub(super) fn not_found_response() -> Response {
    ProblemResponse::from(
        Problem::builder()
            .code(NOT_FOUND_GENERIC)
            .detail(message!(messages, "mcp-path-not-found"))
            .build(),
    )
    .into_response()
}

pub(super) fn timeout_notice_response(notice: String) -> Response {
    let mut response = timeout_response();
    response
        .extensions_mut()
        .insert(ProblemNotice(agent_only(notice)));
    response
}

pub(super) fn timeout_response() -> Response {
    ProblemResponse::from(server_timeout()).into_response()
}

fn not_found_detail(code: &str, error: &(dyn Error + 'static)) -> String {
    let object = match code {
        "space.not_found" => {
            return "This space doesn't exist or you don't have access. Call list_spaces for the IDs of spaces you can use.".to_owned();
        }
        "task.not_found" => "task",
        "checkpoint.not_found" => "checkpoint",
        "verified_item.not_found" => "verified item",
        "knowledge.not_found" => "knowledge entry",
        "person_request.not_found" => "request",
        "suggestion.not_found" => "suggestion",
        "agent_file.not_found" => "file",
        "person.not_found" => "person",
        _ => return error.to_string(),
    };
    format!("This {object} doesn't exist or you don't have access.")
}

fn task_text_code(error: &TaskTextError) -> &'static str {
    match error {
        TaskTextError::Empty => "required",
        TaskTextError::TooLong(_) => "too_long",
        _ => "invalid",
    }
}

fn problem_fields(errors: &[InvalidFieldDocument]) -> Vec<Value> {
    errors
        .iter()
        .map(|error| json!({"field":error.field,"code":error.code,"detail":error.detail}))
        .collect()
}

impl From<DeliveryError> for ToolError {
    fn from(error: DeliveryError) -> Self {
        match error {
            DeliveryError::Caller(error) => Self::from_caller(&error),
            DeliveryError::Database(error) => Self::unexpected(&error),
            DeliveryError::Internal(error) => Self::unexpected(error.as_ref()),
            DeliveryError::Knowledge(error) => error.into(),
            DeliveryError::Membership(error) => Self::from_membership(error),
            DeliveryError::NotFound => Self::operation(
                NOT_FOUND_GENERIC.code,
                "It doesn't exist or you don't have access.".into(),
            ),
            DeliveryError::PersonalContext(error) => Self::from_personal_context(error),
            DeliveryError::Request(error) => error.into(),
            DeliveryError::Space(error) => error.into(),
            DeliveryError::SpaceAccess(error) => Self::from_space_access(&error),
            DeliveryError::Task(error) => error.into(),
            DeliveryError::Tenant(error) => Self::from_tenant(&error),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl ToolError {
    fn from_membership(error: AgentMembershipError) -> Self {
        if let Some(problem) = error.problem() {
            return Self::from_problem(problem);
        }
        match error {
            AgentMembershipError::Space(error) => Self::from_space_access(&error),
            error => Self::unexpected(&error),
        }
    }

    fn from_personal_context(error: PersonalContextError) -> Self {
        match error {
            PersonalContextError::Access(error) => Self::from_space_access(&error),
            PersonalContextError::Held { .. } => error
                .problem()
                .map_or_else(Self::internal, Self::from_problem),
            PersonalContextError::Caller(error) => Self::from_caller(&error),
            PersonalContextError::Database(error) => Self::unexpected(&error),
            PersonalContextError::Internal(error) => Self::unexpected(error.as_ref()),
            PersonalContextError::NotFound => Self::operation(
                NOT_FOUND_GENERIC.code,
                "It doesn't exist or you don't have access.".into(),
            ),
            error => Self::from_operation(error.code(), &error),
        }
    }
}

impl From<CheckpointStepsError> for ToolError {
    fn from(error: CheckpointStepsError) -> Self {
        Self::validation_field("steps", "invalid", &error.to_string())
    }
}

impl From<PersonalContextError> for ToolError {
    fn from(error: PersonalContextError) -> Self {
        match error {
            PersonalContextError::Access(error) => Self::from_space_access(&error),
            PersonalContextError::Held { .. } => error
                .problem()
                .map_or_else(Self::internal, Self::from_problem),
            PersonalContextError::Caller(error) => Self::from_caller(&error),
            PersonalContextError::Database(error) => Self::unexpected(&error),
            PersonalContextError::Internal(error) => Self::unexpected(error.as_ref()),
            PersonalContextError::Archived(_)
            | PersonalContextError::NotFound
            | PersonalContextError::ProposalNotFound
            | PersonalContextError::ProposalPending { .. }
            | PersonalContextError::RevisionChanged => Self::from_operation(error.code(), &error),
            PersonalContextError::Validation {
                code,
                detail,
                field,
                removed,
            } => {
                let mut err = Self::validation_field(field, code, &detail.english());
                err.removed = removed.into_boxed_slice();
                err
            }
            PersonalContextError::ConfirmRequired(_) | _ => Self::internal(),
        }
    }
}

impl From<lorebay_core::GoalError> for ToolError {
    fn from(error: lorebay_core::GoalError) -> Self {
        match error {
            lorebay_core::GoalError::Suggestion(error) => (*error).into(),
            other => other
                .problem()
                .map_or_else(|| Self::unexpected(&other), Self::from_problem),
        }
    }
}

impl From<lorebay_core::SuggestionError> for ToolError {
    fn from(error: lorebay_core::SuggestionError) -> Self {
        use lorebay_core::SuggestionError;
        match error {
            SuggestionError::Goal(error) => error.into(),
            SuggestionError::Access(TaskAccessError::Space(
                error @ SpaceAccessError::Held { .. },
            )) => Self::from_space_access(&error),
            SuggestionError::Task(error) => error.into(),
            SuggestionError::Caller(error) => Self::from_caller(&error),
            error @ SuggestionError::TooMany { retry_at, .. } => {
                let mut failure = Self::from_operation(error.code(), &error);
                failure.context.retry_at = Some(retry_at);
                failure
            }
            error => Self::from_operation(error.code(), &error),
        }
    }
}
