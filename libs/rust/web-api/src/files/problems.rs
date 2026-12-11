use lorebay_core::AgentFileError;
use lorebay_http::payload_too_large;
use lorebay_problem::{ErrorCode, Problem};
use lorebay_storage::StorageError;

use crate::problems::ApiProblem;

impl From<AgentFileError> for ApiProblem {
    fn from(error: AgentFileError) -> Self {
        let error = match error {
            AgentFileError::Access(error) => return error.into(),
            AgentFileError::Caller(error) => return error.into(),
            AgentFileError::Tenant(error) => return error.into(),
            error => error,
        };
        let (status, exit_code, detail) = match &error {
            AgentFileError::InvalidCursor => return lorebay_http::invalid_cursor().into(),
            AgentFileError::InvalidPageSize(_) => return lorebay_http::invalid_limit().into(),
            AgentFileError::InvalidFilter(field) => {
                return Self::invalid(field, "invalid", error.to_string());
            }
            AgentFileError::FileTooLarge | AgentFileError::PartMisaligned => {
                (422, 2, error.to_string())
            }
            AgentFileError::LargerThanDeclared => (413, 2, error.to_string()),
            AgentFileError::PartChanged { received }
            | AgentFileError::StoreIncomplete { received } => (
                409,
                1,
                format!("{error}. The server holds {received} bytes."),
            ),
            AgentFileError::SentBelowReceived { received } => {
                return Self::invalid(
                    "sent",
                    "invalid",
                    format!("{error}. The server holds {received} bytes."),
                );
            }
            AgentFileError::StoreEnded | AgentFileError::VersionDeleted => {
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
            AgentFileError::NotFound | AgentFileError::NotUploaded => return Self::not_found(),
            _ => return Self::internal(&error),
        };
        Self::new(
            ErrorCode {
                code: error.code(),
                status,
                title: "File refused",
                exit_code,
            },
            detail,
        )
    }
}
