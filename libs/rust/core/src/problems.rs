use std::collections::BTreeMap;

use lorebay_problem::{ErrorCode, InvalidField, PreviewItem, Problem};
use serde_json::json;

use crate::{
    AgentMembershipError, CallerError, KnowledgeError, PersonalContextError,
    PersonalContextSharePreview, RefusalKind, SpaceAccessError,
};

impl CallerError {
    /// The common refusal document used by Hosts and HTTP adapters.
    pub fn problem(&self) -> Problem {
        let (status, title, exit_code) = match self {
            Self::AccountDeleted => (401, "Account deleted", 3),
            Self::AgentDisconnected(_) => (403, "Agent connection refused", 3),
            Self::AgentNoSpace(_) => (403, "Agent in no space", 1),
            Self::AgentNotFound => (404, "Not found", 4),
            Self::AgentNotNamed => (422, "Agent connection refused", 2),
            Self::AgentRequired => (403, "Agents only", 1),
            Self::AgentSignInEnded { .. } | Self::AgentSponsorDeparted(_) => {
                (401, "Agent connection refused", 3)
            }
            Self::AgentTooManyWrites { .. } => (429, "Too many writes", 1),
            Self::CliSignInEnded { .. } | Self::SessionEnded => (401, "Sign-in ended", 3),
            Self::InvalidSession => (422, "Validation failed", 2),
            Self::PersonRequired => (403, "People only", 1),
            Self::Refused(refusal) => {
                let exit_code = if refusal.code == "agent.disconnected" {
                    3
                } else {
                    1
                };
                match refusal.kind {
                    RefusalKind::Conflict => (409, "Conflict", exit_code),
                    RefusalKind::Limit => (402, "Limit reached", exit_code),
                    RefusalKind::Rule => (403, "Not allowed", exit_code),
                }
            }
        };
        let mut problem = refusal(self.code(), status, title, exit_code, self.to_string());
        if let Self::AgentTooManyWrites { retry_after, .. } = self {
            problem.retry_after = Some(*retry_after);
        }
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
            Self::SponsorRemoved(_) => (self.code(), 403, "Agent membership refused", 1),
            _ => return None,
        };
        Some(refusal(code, status, title, exit_code, self.to_string()))
    }
}

impl AgentMembershipError {
    /// A shared agent-join refusal; storage errors remain with the Host's mapper.
    pub fn problem(&self) -> Option<Problem> {
        match self {
            Self::Withdrawn(detail) => Some(withdrawn_request(detail)),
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
            Self::NotJoined => Some(join_validation("code", "invalid", self.to_string())),
            Self::NotWaiting(detail) => Some(refusal(
                "agent.not_waiting",
                409,
                "Agent not waiting",
                1,
                detail.clone(),
            )),
            Self::SeveralWaiting(detail) => {
                Some(join_validation("space", "required", detail.clone()))
            }
            Self::AmbiguousAgent(detail) => {
                Some(join_validation("agent", "ambiguous", detail.clone()))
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
            Self::InvalidTool => Some(refusal(
                "validation.failed",
                422,
                "Choose a tool",
                2,
                self.to_string(),
            )),
            _ => None,
        }
    }
}

impl PersonalContextError {
    /// Converts structured Personal context domain failures into Lorebay HTTP/CLI problems.
    pub fn problem(&self) -> Option<Problem> {
        let (code, status, title, exit_code) = match self {
            Self::Access(error) => return error.problem(),
            Self::Caller(error) => return Some(error.problem()),
            Self::Archived(_) => (self.code(), 409, "Conflict", 1),
            Self::ConfirmRequired(preview) => {
                let mut problem = join_validation("confirm", "required", self.to_string());
                problem.preview = Some(vec![PreviewItem::Record(BTreeMap::from([
                    ("space".to_owned(), json!(preview.space)),
                    ("effect".to_owned(), json!(preview.effect)),
                ]))]);
                return Some(problem);
            }
            Self::Database(_) | Self::Internal(_) => return None,
            Self::Held { .. } => (self.code(), 409, "Conflict", 1),
            Self::Knowledge(error) => {
                return match error {
                    KnowledgeError::Access(error) => error.problem(),
                    KnowledgeError::Caller(error) => Some(error.problem()),
                    _ => None,
                };
            }
            Self::NotFound => ("not_found.generic", 404, "Not found", 4),
            Self::PathTaken { .. } => (self.code(), 409, "Conflict", 1),
            Self::ProposalNotFound => {
                return Some(
                    Problem::builder()
                        .code(ErrorCode {
                            code: "not_found.generic",
                            status: 404,
                            title: "Not found",
                            exit_code: 4,
                        })
                        .detail(self.to_string())
                        .build(),
                );
            }
            Self::ProposalPending { .. } | Self::RevisionChanged => {
                (self.code(), 409, "Conflict", 1)
            }
            Self::ShareConfirmRequired(preview) => {
                return Some(share_confirm_preview_problem(preview, self.to_string()));
            }
            Self::Validation {
                code,
                detail,
                field,
                removed,
            } => {
                let mut problem = join_validation(field, code, detail.clone());
                if !removed.is_empty() {
                    problem.removed = Some(removed.iter().map(|item| json!(item)).collect());
                }
                return Some(problem);
            }
        };
        Some(refusal(code, status, title, exit_code, self.to_string()))
    }
}

fn share_confirm_preview_problem(preview: &PersonalContextSharePreview, detail: String) -> Problem {
    let mut problem = join_validation("confirm", "required", detail);
    problem.preview = Some(vec![PreviewItem::Record(BTreeMap::from([
        ("path".to_owned(), json!(preview.path)),
        ("name".to_owned(), json!(preview.name)),
        ("summary".to_owned(), json!(preview.summary)),
        ("body".to_owned(), json!(preview.body)),
        ("audience".to_owned(), json!(preview.audience)),
        ("removed".to_owned(), json!(preview.removed)),
    ]))]);
    problem
}

fn join_validation(field: &'static str, code: &'static str, detail: String) -> Problem {
    let mut problem = refusal(
        "validation.failed",
        422,
        "Validation failed",
        2,
        detail.clone(),
    );
    problem.errors.push(
        InvalidField::builder()
            .field(field)
            .code(code)
            .detail(detail)
            .build(),
    );
    problem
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

fn withdrawn_request(detail: &str) -> Problem {
    refusal(
        "request.already_withdrawn",
        409,
        "Already withdrawn",
        1,
        detail.to_owned(),
    )
}
