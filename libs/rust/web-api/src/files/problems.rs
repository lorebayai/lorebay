use std::collections::BTreeMap;
use std::time::Duration;

use lorebay_core::AgentFileError;
use lorebay_http::{IDEMPOTENCY_IN_PROGRESS, IdempotencyError, payload_too_large};
use lorebay_messages::{Message, Value, message};
use lorebay_problem::{ErrorCode, PreviewItem, Problem, ProblemMembers};
use lorebay_storage::StorageError;
use serde_json::{Map, Value as JsonValue};

use crate::messages;
use crate::problems::{ApiProblem, REQUEST_PREVIEW_CHANGED};

impl From<AgentFileError> for ApiProblem {
    fn from(error: AgentFileError) -> Self {
        match error {
            AgentFileError::Access(error) => error.into(),
            AgentFileError::Caller(error) => error.into(),
            AgentFileError::Tenant(error) => error.into(),
            AgentFileError::TrimConfirm(preview) => {
                let detail = AgentFileError::TrimConfirm(preview.clone()).message();
                let mut problem = lorebay_http::validation_failed(vec![
                    lorebay_problem::InvalidField::builder()
                        .field("confirm")
                        .code("required")
                        .detail(detail.clone())
                        .build(),
                ]);
                problem.detail = detail;
                problem.preview = Some(vec![PreviewItem::Record(BTreeMap::from([
                    ("plan".into(), serde_json::json!(preview.plan)),
                    ("space_id".into(), serde_json::json!(preview.space_id)),
                    ("versions".into(), serde_json::json!(preview.versions)),
                    ("bytes".into(), serde_json::json!(preview.bytes)),
                    ("newest".into(), serde_json::json!(preview.newest)),
                    ("protected".into(), serde_json::json!(preview.protected)),
                    ("more".into(), serde_json::json!(preview.more)),
                    ("expires_at".into(), serde_json::json!(preview.expires_at)),
                ]))]);
                problem.into()
            }
            AgentFileError::TrimReasonRequired => Self::invalid(
                "reason",
                "required",
                AgentFileError::TrimReasonRequired.message(),
            ),
            AgentFileError::TrimUnsupported => lorebay_http::feature_unsupported("trim").into(),
            AgentFileError::DeleteConfirm(preview) => delete_confirm_problem(*preview),
            AgentFileError::PreviewChanged(preview) => preview_changed_problem(*preview),
            AgentFileError::InvalidReason(over) => Self::invalid(
                "reason",
                if over.is_some() {
                    "too_long"
                } else {
                    "required"
                },
                AgentFileError::InvalidReason(over).message(),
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
        AgentFileError::InvalidCapture { .. } => {
            return ApiProblem::invalid("capture", "invalid", error.message());
        }
        AgentFileError::InvalidCursor => return lorebay_http::invalid_cursor().into(),
        AgentFileError::InvalidPageSize(error) => {
            return lorebay_http::invalid_limit(error.largest).into();
        }
        AgentFileError::InvalidFilter(field) | AgentFileError::InvalidVersion(field) => {
            return ApiProblem::invalid(field, "invalid", error.message());
        }
        AgentFileError::NotLinkFile | AgentFileError::NotTaskFile => {
            return ApiProblem::invalid("file", "invalid", error.message());
        }
        AgentFileError::FileTooLarge { .. }
        | AgentFileError::NotCheckFile
        | AgentFileError::PartMisaligned
        | AgentFileError::SecretFound { .. }
        | AgentFileError::ScanUnfinished { .. } => (422, 2, error.message()),
        AgentFileError::GoalRefused { code, detail } => {
            return goal_refused_problem(code, detail);
        }
        AgentFileError::RemovePreview { preview } => {
            return remove_preview_problem(error.message(), preview);
        }
        AgentFileError::LargerThanDeclared => (413, 2, error.message()),
        AgentFileError::PartChanged { received } => (409, 1, part_changed(*received)),
        AgentFileError::StoreIncomplete { received } => (409, 1, store_incomplete(*received)),
        AgentFileError::SentBelowReceived { received } => {
            return ApiProblem::invalid("sent", "invalid", sent_below_received(*received));
        }
        AgentFileError::VersionDeleted { .. } => return version_deleted_problem(error),
        AgentFileError::TrimRoleRequired { .. } => (403, 1, error.message()),
        AgentFileError::TrimPlanExpired | AgentFileError::TrimRunning { .. } => {
            (409, 1, error.message())
        }
        AgentFileError::StoreEnded | AgentFileError::StoreNameTaken => (409, 1, error.message()),
        AgentFileError::Storage(StorageError::KeysUnavailable { retry_after, .. }) => {
            return keys_unavailable(error.message(), *retry_after);
        }
        AgentFileError::PartTooLarge { limit } => {
            return payload_too_large(*limit as usize).into();
        }
        AgentFileError::NotFound | AgentFileError::NotUploaded => return ApiProblem::not_found(),
        AgentFileError::InProgress => {
            return Problem::builder()
                .code(IDEMPOTENCY_IN_PROGRESS)
                .detail(IdempotencyError::InProgress.message())
                .retry_after(Some(Duration::from_secs(1)))
                .build()
                .into();
        }
        _ => return ApiProblem::internal(&error),
    };
    coded_file_problem(&error, (status, exit_code), detail)
}

fn coded_file_problem(
    error: &AgentFileError,
    (status, exit_code): (u16, u8),
    detail: Message,
) -> ApiProblem {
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

fn goal_refused_problem(code: &str, detail: &Message) -> ApiProblem {
    let static_code = match code {
        "goal.check_changed" => "goal.check_changed",
        "goal.check_wording_removed" => "goal.check_wording_removed",
        "goal.state_invalid" => "goal.state_invalid",
        "knowledge.entry_removed" => "knowledge.entry_removed",
        "knowledge.version_changed" => "knowledge.version_changed",
        "knowledge.rules_limit_reached" => "knowledge.rules_limit_reached",
        "access.role_not_allowed" => "access.role_not_allowed",
        "space.archived" => "space.archived",
        "space.held" => "space.held",
        "not_found.generic" => "not_found.generic",
        _ => "validation.failed",
    };
    let status = match static_code {
        "access.role_not_allowed" => 403,
        "not_found.generic" => 404,
        "goal.check_changed"
        | "goal.check_wording_removed"
        | "goal.state_invalid"
        | "knowledge.entry_removed"
        | "knowledge.version_changed"
        | "knowledge.rules_limit_reached"
        | "space.archived"
        | "space.held" => 409,
        _ => 422,
    };
    let exit_code = match status {
        404 => 4,
        422 => 2,
        _ => 1,
    };
    ApiProblem::new(
        ErrorCode {
            code: static_code,
            status,
            title: "File refused",
            exit_code,
        },
        detail.clone(),
    )
}

fn remove_preview_problem(detail: Message, preview: &[lorebay_problem::PreviewItem]) -> ApiProblem {
    let mut problem = lorebay_http::validation_failed(vec![
        lorebay_problem::InvalidField::builder()
            .field("confirm")
            .code("required")
            .detail(detail)
            .build(),
    ]);
    problem.preview = Some(preview.to_vec());
    problem.into()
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

fn delete_preview_items(
    preview: lorebay_core::FileVersionDeletePreview,
) -> (Vec<PreviewItem>, Option<String>) {
    let confirmation = preview.confirmation;
    let record = BTreeMap::from([
        ("number".into(), serde_json::json!(preview.number)),
        ("size".into(), serde_json::json!(preview.size)),
        ("created_at".into(), serde_json::json!(preview.created_at)),
        ("checks".into(), serde_json::json!(preview.checks)),
        ("results".into(), serde_json::json!(preview.results)),
        ("pins".into(), serde_json::json!(preview.pins)),
    ]);
    let items = vec![
        PreviewItem::Record(record),
        PreviewItem::Line(error_message()),
    ];
    (items, confirmation)
}

fn delete_confirm_problem(preview: lorebay_core::FileVersionDeletePreview) -> ApiProblem {
    let (items, confirmation) = delete_preview_items(preview);
    let mut problem = lorebay_http::validation_failed(vec![
        lorebay_problem::InvalidField::builder()
            .field("confirm")
            .code("required")
            .detail(error_message())
            .build(),
    ]);
    problem.detail = error_message();
    problem.preview = Some(items);
    problem.confirmation = confirmation;
    problem.into()
}

fn preview_changed_problem(preview: lorebay_core::FileVersionDeletePreview) -> ApiProblem {
    let detail = AgentFileError::PreviewChanged(Box::new(preview.clone())).message();
    let (items, confirmation) = delete_preview_items(preview);
    let mut problem = Problem::builder()
        .code(REQUEST_PREVIEW_CHANGED)
        .detail(detail)
        .build();
    problem.preview = Some(items);
    problem.confirmation = confirmation;
    problem.into()
}

fn error_message() -> Message {
    message!(messages, "web-api-file-delete-confirm")
}
