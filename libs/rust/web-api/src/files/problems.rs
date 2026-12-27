use std::time::Duration;

use lorebay_core::AgentFileError;
use lorebay_http::payload_too_large;
use lorebay_messages::{Message, Value, message};
use lorebay_problem::{ErrorCode, Problem};
use lorebay_storage::StorageError;

use crate::messages;
use crate::problems::ApiProblem;

impl From<AgentFileError> for ApiProblem {
    fn from(error: AgentFileError) -> Self {
        match error {
            AgentFileError::Access(error) => error.into(),
            AgentFileError::Caller(error) => error.into(),
            AgentFileError::Tenant(error) => error.into(),
            AgentFileError::Text { field, error } => {
                Self::invalid(field, "invalid", error.message())
            }
            error => file_problem(error),
        }
    }
}

fn received_count(received: u64) -> Value {
    Value::Count(i64::try_from(received).unwrap_or(i64::MAX))
}

fn file_problem(error: AgentFileError) -> ApiProblem {
    let (status, exit_code, detail) = match &error {
        AgentFileError::InvalidCursor => return lorebay_http::invalid_cursor().into(),
        AgentFileError::InvalidPageSize(error) => {
            return lorebay_http::invalid_limit(error.largest).into();
        }
        AgentFileError::InvalidFilter(field) => {
            return ApiProblem::invalid(field, "invalid", error.message());
        }
        AgentFileError::FileTooLarge
        | AgentFileError::PartMisaligned
        | AgentFileError::SecretFound { .. }
        | AgentFileError::ScanUnfinished { .. } => (422, 2, error.message()),
        AgentFileError::LargerThanDeclared => (413, 2, error.message()),
        AgentFileError::PartChanged { received } => (409, 1, part_changed(*received)),
        AgentFileError::StoreIncomplete { received } => (409, 1, store_incomplete(*received)),
        AgentFileError::SentBelowReceived { received } => {
            return ApiProblem::invalid("sent", "invalid", sent_below_received(*received));
        }
        AgentFileError::StoreEnded
        | AgentFileError::StoreNameTaken
        | AgentFileError::VersionDeleted { .. } => (409, 1, error.message()),
        AgentFileError::Storage(StorageError::KeysUnavailable { retry_after, .. }) => {
            return keys_unavailable(error.message(), *retry_after);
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

fn part_changed(received: u64) -> Message {
    message!(
        messages,
        "web-api-file-part-changed",
        received = received_count(received),
    )
}

fn store_incomplete(received: u64) -> Message {
    message!(
        messages,
        "web-api-file-store-incomplete",
        received = received_count(received),
    )
}

fn sent_below_received(received: u64) -> Message {
    message!(
        messages,
        "web-api-file-sent-below-received",
        received = received_count(received),
    )
}

fn keys_unavailable(detail: Message, retry_after: Duration) -> ApiProblem {
    Problem::builder()
        .code(ErrorCode {
            code: "storage.keys_unavailable",
            status: 503,
            title: "Keys unavailable",
            exit_code: 8,
        })
        .detail(detail)
        .retry_after(Some(retry_after))
        .build()
        .into()
}
