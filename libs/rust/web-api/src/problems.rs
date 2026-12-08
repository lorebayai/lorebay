use std::error::Error as StdError;

use axum::response::{IntoResponse, Response};
use lorebay_core::{
    CallerError, Refusal, RefusalKind, SpaceAccessError, SpaceError, SpaceInputError,
    SpaceMemberError, TenantError,
};
use lorebay_database::is_database_timeout;
use lorebay_http::{
    NOT_FOUND_GENERIC, ProblemResponse, invalid_cursor, invalid_limit, server_internal,
    server_timeout, validation_failed,
};
use lorebay_problem::{ErrorCode, InvalidField, Problem};

pub(crate) const ACCESS_ROLE_NOT_ALLOWED: ErrorCode = ErrorCode {
    code: "access.role_not_allowed",
    status: 403,
    title: "Role not allowed",
    exit_code: 1,
};
pub(crate) const CALLER_PERSON_ONLY: ErrorCode = ErrorCode {
    code: "caller.person_only",
    status: 403,
    title: "People only",
    exit_code: 1,
};
pub(crate) const MEMBER_NOT_IN_TENANT: ErrorCode = ErrorCode {
    code: "member.not_in_tenant",
    status: 409,
    title: "Not in the namespace",
    exit_code: 1,
};
pub(crate) const SPACE_SLUG_TAKEN: ErrorCode = ErrorCode {
    code: "space.slug_taken",
    status: 409,
    title: "Slug taken",
    exit_code: 1,
};
pub(crate) const TASK_AGENT_ONLY: ErrorCode = ErrorCode {
    code: "task.agent_only",
    status: 403,
    title: "Agents only",
    exit_code: 1,
};
pub(crate) const TENANT_PERSONAL_NAMESPACE: ErrorCode = ErrorCode {
    code: "tenant.personal_namespace",
    status: 409,
    title: "Personal namespace",
    exit_code: 1,
};

/// A Web API refusal; the server's `apply_problems` layer renders it.
#[derive(Debug)]
pub(crate) struct ApiProblem(ProblemResponse);

impl ApiProblem {
    pub(crate) fn new(code: ErrorCode, detail: impl Into<String>) -> Self {
        Problem::builder().code(code).detail(detail).build().into()
    }

    pub(crate) fn not_found() -> Self {
        Self::new(
            NOT_FOUND_GENERIC,
            "It doesn't exist or you don't have access.",
        )
    }

    pub(crate) fn invalid(field: &str, code: &str, detail: impl Into<String>) -> Self {
        validation_failed(vec![
            InvalidField::builder()
                .field(field)
                .code(code)
                .detail(detail)
                .build(),
        ])
        .into()
    }

    pub(crate) fn internal(error: &(dyn StdError + 'static)) -> Self {
        if is_database_timeout(error) {
            tracing::warn!(%error, "web api operation timed out");
            server_timeout().into()
        } else {
            tracing::error!(%error, "web api operation failed");
            server_internal().into()
        }
    }
}

impl From<Problem> for ApiProblem {
    fn from(problem: Problem) -> Self {
        Self(problem.into())
    }
}

impl From<ProblemResponse> for ApiProblem {
    fn from(problem: ProblemResponse) -> Self {
        Self(problem)
    }
}

impl IntoResponse for ApiProblem {
    fn into_response(self) -> Response {
        self.0.into_response()
    }
}

impl From<CallerError> for ApiProblem {
    fn from(error: CallerError) -> Self {
        match error {
            CallerError::AgentRequired => Self::new(TASK_AGENT_ONLY, error.to_string()),
            CallerError::PersonRequired => Self::new(CALLER_PERSON_ONLY, error.to_string()),
            CallerError::Refused(refusal) => refusal.into(),
            error => Self::internal(&error),
        }
    }
}

impl From<Refusal> for ApiProblem {
    fn from(refusal: Refusal) -> Self {
        let (status, title) = match refusal.kind {
            RefusalKind::Limit => (402, "Limit reached"),
            RefusalKind::Rule => (403, "Not allowed"),
        };
        let code = ErrorCode {
            code: refusal.code,
            status,
            title,
            exit_code: 1,
        };
        Self::new(code, refusal.sentence)
    }
}

impl From<TenantError> for ApiProblem {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Caller(error) => error.into(),
            TenantError::NotFound => Self::not_found(),
            TenantError::PersonalNamespace { .. }
            | TenantError::PersonalNamespaceDeletion { .. } => {
                Self::new(TENANT_PERSONAL_NAMESPACE, error.to_string())
            }
            error => Self::internal(&error),
        }
    }
}

impl From<SpaceAccessError> for ApiProblem {
    fn from(error: SpaceAccessError) -> Self {
        match error {
            SpaceAccessError::NotFound => Self::not_found(),
            SpaceAccessError::PermissionRequired => {
                Self::new(ACCESS_ROLE_NOT_ALLOWED, error.to_string())
            }
            SpaceAccessError::Tenant(error) => error.into(),
            error => Self::internal(&error),
        }
    }
}

impl From<SpaceInputError> for ApiProblem {
    fn from(error: SpaceInputError) -> Self {
        Self::invalid(error.field(), error.field_code(), error.to_string())
    }
}

impl From<SpaceError> for ApiProblem {
    fn from(error: SpaceError) -> Self {
        match error {
            SpaceError::Access(error) => error.into(),
            SpaceError::Caller(error) => error.into(),
            SpaceError::Tenant(error) => error.into(),
            SpaceError::Input(error) => error.into(),
            SpaceError::InvalidCursor => invalid_cursor().into(),
            SpaceError::InvalidPageSize(_) => invalid_limit().into(),
            SpaceError::SlugTaken { .. } => Self::new(SPACE_SLUG_TAKEN, error.to_string()),
            error => Self::internal(&error),
        }
    }
}

impl From<SpaceMemberError> for ApiProblem {
    fn from(error: SpaceMemberError) -> Self {
        match error {
            SpaceMemberError::Access(error) => error.into(),
            SpaceMemberError::Caller(error) => error.into(),
            SpaceMemberError::InvalidCursor => invalid_cursor().into(),
            SpaceMemberError::NotFound => Self::not_found(),
            SpaceMemberError::UserNotFound => Self::new(MEMBER_NOT_IN_TENANT, error.to_string()),
            error => Self::internal(&error),
        }
    }
}
