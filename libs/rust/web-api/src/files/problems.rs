use std::collections::BTreeMap;
use std::time::Duration;

use lorebay_core::AgentFileError;
use lorebay_http::payload_too_large;
use lorebay_messages::{Message, Value, message};
use lorebay_problem::{ErrorCode, PreviewItem, Problem, ProblemMembers};
use lorebay_storage::StorageError;
use serde_json::{Map, Value as JsonValue};

use crate::messages;
use crate::problems::ApiProblem;

impl From<AgentFileError> for ApiProblem {
    fn from(error: AgentFileError) -> Self {
        match error {
            AgentFileError::Access(error) => error.into(),
            AgentFileError::Caller(error) => error.into(),
            AgentFileError::Tenant(error) => error.into(),
            AgentFileError::DeleteConfirm(preview) => {
                let record = BTreeMap::from([
                    ("number".into(), serde_json::json!(preview.number)),
                    ("size".into(), serde_json::json!(preview.size)),
                    ("created_at".into(), serde_json::json!(preview.created_at)),
                    ("checks".into(), serde_json::json!(preview.checks)),
                    ("results".into(), serde_json::json!(preview.results)),
                    ("pins".into(), serde_json::json!(preview.pins)),
                ]);
                let mut problem = lorebay_http::validation_failed(Vec::new());
                problem.detail = error_message();
                problem.preview = Some(vec![
                    PreviewItem::Record(record),
                    PreviewItem::Line(error_message()),
                ]);
                problem.into()
            }
            AgentFileError::InvalidReason => Self::invalid(
                "reason",
                "required",
                AgentFileError::InvalidReason.message(),
            ),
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
        AgentFileError::VersionDeleted { .. } => return version_deleted_problem(error),
        AgentFileError::StoreEnded | AgentFileError::StoreNameTaken => (409, 1, error.message()),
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

fn version_deleted_problem(error: AgentFileError) -> ApiProblem {
    let code = ErrorCode {
        code: error.code(),
        status: 409,
        title: "File refused",
        exit_code: 1,
    };
    let detail = error.message();
    if let AgentFileError::VersionDeleted {
        tombstone_code: Some(tombstone_code),
        tombstone_values: Some(tombstone_values),
        ..
    } = error
    {
        let members = Map::from_iter([
            (
                "tombstone_code".to_owned(),
                JsonValue::String(tombstone_code),
            ),
            (
                "tombstone_values".to_owned(),
                JsonValue::Object(tombstone_values),
            ),
        ]);
        if let Ok(members) = ProblemMembers::try_from(members) {
            return Problem::builder()
                .code(code)
                .detail(detail)
                .members(members)
                .build()
                .into();
        }
    }
    ApiProblem::new(code, detail)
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

fn error_message() -> Message {
    message!(messages, "web-api-file-delete-confirm")
}
