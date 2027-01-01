use crate::{OverLimit, TaskTextError};
use lorebay_messages::{Message, Value, message};
use sea_orm::DbErr;
use thiserror::Error;

use super::{CallerError, KnowledgeInputError, PageSizeError, SpaceAccessError};
use crate::messages;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum KnowledgeError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{}", self.message().english())]
    ConfirmMismatch,
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{}", self.message().english())]
    EntryRemoved,
    #[error("{}", self.message().english())]
    EraseConfirm(super::EraseKnowledgePreview),
    #[error(transparent)]
    File(#[from] super::AgentFileError),
    #[error(transparent)]
    Input(#[from] KnowledgeInputError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidCursor,
    #[error("{}", self.message().english())]
    InvalidFilter,
    #[error("{}", self.message().english())]
    InvalidHealthFlag,
    #[error("{}", self.message().english())]
    InvalidHealthFolder,
    #[error("{}", self.message().english())]
    InvalidInput {
        field: &'static str,
        code: &'static str,
        detail: Message,
    },
    #[error("{}", self.message().english())]
    InvalidMarkBatch { limit: u64 },
    #[error("{}", self.message().english())]
    InvalidMarkVersionConflict,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("{}", self.message().english())]
    InvalidReviewDate,
    #[error("{}", self.message().english())]
    KeywordTooLong(OverLimit),
    #[error("{}", self.message().english())]
    MergeAvailable(i64, String),
    #[error("{}", self.message().english())]
    NameTaken { deleted: bool },
    #[error("{}", self.message().english())]
    NameTakenByProposal {
        request_key: String,
        request_id: String,
    },
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    OwnVersionMark,
    #[error("{}", self.message().english())]
    PreviewChanged(super::EraseKnowledgePreview),
    #[error("{}", self.message().english())]
    ProposalOpen { proposal: String },
    #[error("{}", self.message().english())]
    RelayNotAllowed(Message),
    #[error("{}", self.message().english())]
    RulesLimitReached { needed: u64, left: u64 },
    #[error("{}", self.message().english())]
    Unsupported,
    #[error("{}", self.message().english())]
    VersionChanged { current_version: i64 },
}

impl KnowledgeError {
    /// The refusal's words; empty for failures answered as server errors.
    pub fn message(&self) -> Message {
        let count = |value: u64| Value::Count(i64::try_from(value).unwrap_or(i64::MAX));
        match self {
            Self::KeywordTooLong(length) => TaskTextError::TooLong(*length).message(),
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::EntryRemoved => message!(messages, "knowledge-entry-removed"),
            Self::EraseConfirm(preview) => preview.confirm_message(),
            Self::File(error) => error.message(),
            Self::ProposalOpen { proposal } => proposal_open_message(proposal),
            Self::ConfirmMismatch => message!(messages, "knowledge-confirm-mismatch"),
            Self::Input(error) => error.message(),
            Self::InvalidCursor => message!(messages, "request-invalid-query-invalid-cursor"),
            Self::InvalidFilter => message!(messages, "request-invalid-query-knowledge-filter"),
            Self::InvalidHealthFlag => {
                message!(messages, "request-invalid-query-knowledge-health-flag")
            }
            Self::InvalidHealthFolder => {
                message!(messages, "request-invalid-query-knowledge-health-folder")
            }
            Self::InvalidInput { detail, .. } => detail.clone(),
            Self::InvalidMarkBatch { .. }
            | Self::InvalidMarkVersionConflict
            | Self::InvalidReviewDate
            | Self::InvalidPageSize(_) => invalid_knowledge_message(self),
            Self::NameTaken { deleted: true } => {
                message!(messages, "knowledge-name-taken-deleted")
            }
            Self::NameTaken { deleted: false } => message!(messages, "knowledge-name-taken"),
            Self::NameTakenByProposal { request_key, .. } => message!(
                messages,
                "knowledge-name-taken-proposal",
                request = Value::Text(request_key.clone()),
            ),
            Self::NotFound => message!(messages, "knowledge-not-found"),
            Self::OwnVersionMark => message!(messages, "knowledge-own-version-mark"),
            Self::PreviewChanged(_) => message!(messages, "core-preview-changed"),
            Self::RelayNotAllowed(msg) => msg.clone(),
            Self::RulesLimitReached { needed, left } => message!(
                messages,
                "knowledge-rules-limit-reached",
                needed = count(*needed),
                left = count(*left),
            ),
            Self::Unsupported => {
                message!(messages, "core-server-feature-unsupported-knowledge-search")
            }
            Self::VersionChanged { current_version } | Self::MergeAvailable(current_version, _) => {
                message!(
                    messages,
                    "knowledge-version-changed",
                    current_version = Value::Count(*current_version),
                )
            }
        }
    }

    pub const fn code(&self) -> &'static str {
        match self {
            Self::KeywordTooLong(_) => "request.invalid_query",
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::File(error) => error.code(),
            Self::Input(_) => "request.invalid_body",
            Self::EraseConfirm(_) => "validation.failed",
            Self::ConfirmMismatch => "knowledge.confirm_mismatch",
            Self::EntryRemoved => "knowledge.entry_removed",
            Self::ProposalOpen { .. } => "knowledge.proposal_open",
            Self::InvalidCursor
            | Self::InvalidFilter
            | Self::InvalidHealthFlag
            | Self::InvalidHealthFolder
            | Self::InvalidPageSize(_) => "request.invalid_query",
            Self::InvalidInput { .. }
            | Self::InvalidMarkBatch { .. }
            | Self::InvalidMarkVersionConflict
            | Self::InvalidReviewDate => "validation.failed",
            Self::NameTaken { .. } | Self::NameTakenByProposal { .. } => "knowledge.name_taken",
            Self::NotFound => "knowledge.not_found",
            Self::OwnVersionMark => "access.role_not_allowed",
            Self::PreviewChanged(_) => "request.preview_changed",
            Self::RelayNotAllowed(_) => "request.relay_not_allowed",
            Self::RulesLimitReached { .. } => "knowledge.rules_limit_reached",
            Self::Unsupported => "server.feature_unsupported",
            Self::VersionChanged { .. } | Self::MergeAvailable(..) => "knowledge.version_changed",
        }
    }
}

fn invalid_knowledge_message(error: &KnowledgeError) -> Message {
    match error {
        KnowledgeError::InvalidMarkBatch { limit } => message!(
            messages,
            "knowledge-invalid-mark-batch",
            limit = Value::Count(i64::try_from(*limit).unwrap_or(i64::MAX)),
        ),
        KnowledgeError::InvalidMarkVersionConflict => {
            message!(messages, "knowledge-invalid-mark-version-conflict")
        }
        KnowledgeError::InvalidReviewDate => message!(messages, "knowledge-invalid-review-date"),
        KnowledgeError::InvalidPageSize(error) => error.message(),
        _ => Message::default(),
    }
}

fn proposal_open_message(proposal: &str) -> Message {
    message!(
        messages,
        "knowledge-proposal-open",
        proposal = Value::Text(proposal.to_owned())
    )
}
