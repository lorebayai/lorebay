use lorebay_core::AgentFileError;
use lorebay_http::payload_too_large;
use lorebay_problem::{ErrorCode, Problem};
use lorebay_storage::StorageError;

use crate::problems::ApiProblem;

impl From<AgentFileError> for ApiProblem {
    fn from(error: AgentFileError) -> Self {
        match error {
            AgentFileError::Access(error) => error.into(),
            AgentFileError::Caller(error) => error.into(),
            AgentFileError::Tenant(error) => error.into(),
            AgentFileError::Text { field, error } => {
                Self::invalid(field, "invalid", error.to_string())
            }
            error => file_problem(error),
        }
    }
}

fn file_problem(error: AgentFileError) -> ApiProblem {
    let (status, exit_code, detail) = match &error {
        AgentFileError::InvalidCursor => return lorebay_http::invalid_cursor().into(),
        AgentFileError::InvalidPageSize(_) => return lorebay_http::invalid_limit().into(),
        AgentFileError::InvalidFilter(field) => {
            return ApiProblem::invalid(field, "invalid", error.to_string());
        }
        AgentFileError::FileTooLarge
        | AgentFileError::PartMisaligned
        | AgentFileError::SecretFound { .. }
        | AgentFileError::ScanUnfinished { .. } => (422, 2, error.to_string()),
        AgentFileError::LargerThanDeclared => (413, 2, error.to_string()),
        AgentFileError::PartChanged { received } | AgentFileError::StoreIncomplete { received } => {
            (
                409,
                1,
                format!("{error}. The server holds {received} bytes."),
            )
        }
        AgentFileError::SentBelowReceived { received } => {
            return ApiProblem::invalid(
                "sent",
                "invalid",
                format!("{error}. The server holds {received} bytes."),
            );
        }
        AgentFileError::StoreEnded | AgentFileError::VersionDeleted { .. } => {
            (409, 1, error.to_string())
        }
        AgentFileError::Storage(StorageError::KeysUnavailable { retry_after, .. }) => {
            return Problem::builder()
                .code(ErrorCode {
                    code: "storage.keys_unavailable",
                    status: 503,
                    title: "Keys unavailable",
                    exit_code: 8,
                })
                .detail("Couldn't open this file. Try again in a moment.")
                .retry_after(Some(*retry_after))
                .build()
                .into();
        }
        AgentFileError::PartTooLarge => {
            return payload_too_large(lorebay_core::PART_SIZE_LIMIT as usize).into();
        }
        AgentFileError::NotFound | AgentFileError::NotUploaded => return ApiProblem::not_found(),
        _ => return ApiProblem::internal(&error),
    };
    ApiProblem::new(
        ErrorCode {
            code: error.code(),
            status,
            title: match &error {
                AgentFileError::SecretFound { .. } => "Secret found",
                AgentFileError::ScanUnfinished { .. } => "Scan unfinished",
                _ => "File refused",
            },
            exit_code,
        },
        detail,
    )
}
