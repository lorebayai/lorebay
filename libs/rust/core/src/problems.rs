use lorebay_problem::{ErrorCode, InvalidField, Problem};

use crate::{AgentMembershipError, CallerError, RefusalKind, SpaceAccessError};

impl CallerError {
    /// The common refusal document used by Hosts and HTTP adapters.
    pub fn problem(&self) -> Problem {
        let (status, title, exit_code) = match self {
            Self::AccountDeleted => (401, "Account deleted", 3),
            Self::AgentDisconnected => (403, "Agent connection refused", 3),
            Self::AgentNotFound => (404, "Not found", 4),
            Self::AgentNotNamed => (422, "Agent connection refused", 2),
            Self::AgentRequired => (403, "Agents only", 1),
            Self::AgentSignInEnded { .. } => (401, "Agent connection refused", 3),
            Self::CliSignInEnded { .. } | Self::SessionEnded => (401, "Sign-in ended", 3),
            Self::InvalidSession => (422, "Validation failed", 2),
            Self::PersonRequired => (403, "People only", 1),
            Self::Refused(refusal) => match refusal.kind {
                RefusalKind::Limit => (402, "Limit reached", 1),
                RefusalKind::Rule => (403, "Not allowed", 1),
            },
        };
        let mut problem = refusal(self.code(), status, title, exit_code, self.to_string());
        if matches!(self, Self::InvalidSession) {
            problem.errors.push(
                InvalidField::builder()
                    .field("session_id")
                    .code("too_long")
                    .detail(self.to_string())
                    .build(),
            );
        }
        problem
    }
}

impl SpaceAccessError {
    /// A shared caller or membership refusal; storage and tenant errors stay typed.
    pub fn problem(&self) -> Option<Problem> {
        let (code, status, title, exit_code) = match self {
            Self::Caller(error) => return Some(error.problem()),
            Self::Tenant(crate::TenantError::Caller(error)) => return Some(error.problem()),
            Self::AgentDeclined { .. } => (self.code(), 403, "Agent membership refused", 1),
            Self::AgentDisconnected { .. } => (self.code(), 403, "Agent membership refused", 3),
            Self::AgentJoinWaiting { .. } => (self.code(), 403, "Agent membership refused", 5),
            Self::NotFound | Self::Tenant(crate::TenantError::NotFound) => {
                ("not_found.generic", 404, "Not found", 4)
            }
            Self::PermissionRequired => (self.code(), 403, "Role not allowed", 1),
            _ => return None,
        };
        Some(refusal(code, status, title, exit_code, self.to_string()))
    }
}

impl AgentMembershipError {
    /// A shared agent-join refusal; storage errors remain with the Host's mapper.
    pub fn problem(&self) -> Option<Problem> {
        match self {
            Self::Caller(error) => Some(error.problem()),
            Self::Space(error) => error.problem(),
            Self::NotFound => Some(refusal(
                "not_found.generic",
                404,
                "Not found",
                4,
                self.to_string(),
            )),
            Self::PermissionRequired => {
                SpaceAccessError::PermissionRequired
                    .problem()
                    .map(|mut problem| {
                        problem.detail = self.to_string();
                        problem
                    })
            }
            Self::NotJoined => {
                let mut problem = refusal(
                    "validation.failed",
                    422,
                    "Validation failed",
                    2,
                    self.to_string(),
                );
                problem.errors.push(
                    InvalidField::builder()
                        .field("code")
                        .code("invalid")
                        .detail(self.to_string())
                        .build(),
                );
                Some(problem)
            }
            Self::SponsorNotMember => Some(refusal(
                "space.sponsor_not_member",
                403,
                "Sponsor not a member",
                1,
                self.to_string(),
            )),
            Self::InvalidCode => Some(refusal(
                "space.join_code_invalid",
                409,
                "Invalid join code",
                1,
                self.to_string(),
            )),
            _ => None,
        }
    }
}

fn refusal(
    code: &'static str,
    status: u16,
    title: &'static str,
    exit_code: u8,
    detail: String,
) -> Problem {
    // Generic absence must not reveal which lookup or access check failed.
    let detail = if code == "not_found.generic" {
        "It doesn't exist or you don't have access.".to_owned()
    } else {
        detail
    };
    Problem::builder()
        .code(ErrorCode {
            code,
            status,
            title,
            exit_code,
        })
        .detail(detail)
        .build()
}
