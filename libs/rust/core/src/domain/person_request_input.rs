use lorebay_messages::{Message, message};
use sea_orm::DbErr;
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

use uuid::Uuid;

use super::{KnowledgeProposal, KnowledgeTarget, StepUpWait};

use super::{
    CallerError, KnowledgeChanges, KnowledgeError, KnowledgeInputError, NewKnowledgeEntry,
    PageSizeError, SpaceAccessError, SpaceError, TaskAccessError, TaskKeyword, TaskTarget,
    VersionedKnowledgeTarget,
};

use super::knowledge_input::validate_rationale;
use crate::{Caller, SpaceMemberError, TextSanitizer, messages};

pub const PERSON_REQUEST_REASON_MAX_CHARACTERS: usize = 2000;
// Matches the space_step_up_proposal_hash_check database ceiling.
pub const PROPOSAL_HASH_MAX_CHARACTERS: usize = 256;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PersonRequestAction {
    Change,
    Create,
    Delete,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PersonRequestStatus {
    Approved,
    Dismissed,
    Pending,
    Rejected,
    Resolved,
    Stale,
    Withdrawn,
}

impl PersonRequestStatus {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Approved => "approved",
            Self::Dismissed => "dismissed",
            Self::Pending => "pending",
            Self::Rejected => "rejected",
            Self::Resolved => "resolved",
            Self::Stale => "stale",
            Self::Withdrawn => "withdrawn",
        }
    }
}

impl TryFrom<&str> for PersonRequestStatus {
    type Error = PersonRequestError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "approved" => Ok(Self::Approved),
            "dismissed" => Ok(Self::Dismissed),
            "pending" => Ok(Self::Pending),
            "rejected" => Ok(Self::Rejected),
            "resolved" => Ok(Self::Resolved),
            "stale" => Ok(Self::Stale),
            "withdrawn" => Ok(Self::Withdrawn),
            _ => Err(PersonRequestError::InvalidFilter),
        }
    }
}

#[derive(Clone, Debug)]
pub enum PersonRequestContent {
    Change {
        target: VersionedKnowledgeTarget,
        changes: KnowledgeChanges,
        rationale: Option<String>,
    },
    Create {
        entry: NewKnowledgeEntry,
        rationale: Option<String>,
    },
    Delete {
        target: VersionedKnowledgeTarget,
        rationale: Option<String>,
    },
}

#[derive(Clone, Copy, Debug)]
pub enum PersonRequestSource<'a> {
    Space(&'a str),
    Task(TaskTarget<'a>),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonRequestRevision {
    pub proposal_id: String,
    pub changes: Option<KnowledgeChanges>,
}

#[derive(Clone, Debug)]
pub struct PersonRequestFilters {
    pub(super) status: Option<PersonRequestStatus>,
    pub(super) keyword: Option<TaskKeyword>,
}

impl PersonRequestFilters {
    pub fn new(
        status: Option<PersonRequestStatus>,
        keyword: Option<String>,
    ) -> Result<Self, PersonRequestError> {
        if status.is_some_and(|status| {
            !matches!(
                status,
                PersonRequestStatus::Pending
                    | PersonRequestStatus::Resolved
                    | PersonRequestStatus::Stale
                    | PersonRequestStatus::Withdrawn
            )
        }) {
            return Err(PersonRequestError::InvalidFilter);
        }
        let keyword = keyword
            .map(|value| {
                TaskKeyword::try_from(value).map_err(|_| PersonRequestError::InvalidFilter)
            })
            .transpose()?;
        Ok(Self { status, keyword })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum DeclineReason {
    Duplicate,
    NotNeeded,
    NotTrue,
    WrongPlace,
}

#[derive(Clone, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DuplicateEntryRef {
    pub id: String,
    pub key: String,
    #[schema(required = true)]
    pub short_link: Option<String>,
    pub path: String,
}

impl DeclineReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::NotNeeded => "not_needed",
            Self::NotTrue => "not_true",
            Self::WrongPlace => "wrong_place",
        }
    }
    pub(super) const fn label(self) -> &'static str {
        match self {
            Self::Duplicate => "Duplicate",
            Self::NotNeeded => "Not needed",
            Self::NotTrue => "Not true",
            Self::WrongPlace => "Wrong place",
        }
    }
}

impl TryFrom<&str> for DeclineReason {
    type Error = PersonRequestError;
    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "duplicate" => Ok(Self::Duplicate),
            "not_needed" => Ok(Self::NotNeeded),
            "not_true" => Ok(Self::NotTrue),
            "wrong_place" => Ok(Self::WrongPlace),
            _ => Err(PersonRequestError::Validation {
                field: "reason",
                detail: "Choose duplicate, not_true, wrong_place or not_needed.".into(),
            }),
        }
    }
}

#[derive(Clone, Debug)]
pub struct PersonRequestRejection {
    pub quote: Option<String>,
    pub from_step_up_page: bool,
    pub(super) hash: String,
    pub(super) reason: Option<DeclineReason>,
    pub(super) duplicate_of: Option<KnowledgeTarget>,
    pub(super) text: Option<String>,
}

impl PersonRequestRejection {
    pub fn new(
        hash: String,
        reason: Option<DeclineReason>,
        duplicate_of: Option<KnowledgeTarget>,
        text: Option<String>,
    ) -> Result<Self, PersonRequestError> {
        validate_proposal_hash(&hash)?;
        if (reason == Some(DeclineReason::Duplicate)) != duplicate_of.is_some() {
            return Err(PersonRequestError::InvalidDuplicateOf);
        }
        if text.as_ref().is_some_and(|text| {
            text.trim().is_empty()
                || text.contains('\0')
                || text.chars().count() > PERSON_REQUEST_REASON_MAX_CHARACTERS
        }) {
            return Err(PersonRequestError::InvalidReason);
        }
        Ok(Self {
            quote: None,
            from_step_up_page: false,
            hash,
            reason,
            duplicate_of,
            text,
        })
    }
}

pub fn validate_proposal_hash(hash: &str) -> Result<(), PersonRequestError> {
    if hash.trim().is_empty()
        || hash.contains('\0')
        || hash.chars().count() > PROPOSAL_HASH_MAX_CHARACTERS
    {
        return Err(PersonRequestError::InvalidHash);
    }
    Ok(())
}

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PersonRequestError {
    #[error(transparent)]
    Access(#[from] SpaceAccessError),
    #[error("{0}")]
    AlreadyDecided(String),
    #[error("{0}")]
    AlreadyStale(String),
    #[error("{}", self.message().english())]
    AmbiguousKey,
    #[error("{}", self.message().english())]
    BrowserOnly,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("Read what taking back the {noun} does, then confirm.")]
    ConfirmRequired {
        noun: &'static str,
        preview: Vec<String>,
    },
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("Request is already decided")]
    Decided,
    #[error("Provide at least one proposal.")]
    EmptyBatch,
    #[error(transparent)]
    Input(#[from] KnowledgeInputError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("Name a live published entry in this space.")]
    InvalidDuplicateOf,
    #[error(
        "Expected a valid status, a keyword of 1 to 200 characters without NUL bytes, and space and agent filters without NUL bytes."
    )]
    InvalidFilter,
    #[error("{}", self.message().english())]
    InvalidHash,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("{}", self.message().english())]
    InvalidProposal,
    #[error("Provide text of 1 to 2000 characters without NUL bytes.")]
    InvalidReason,
    #[error(transparent)]
    Knowledge(KnowledgeError),
    /// A member change's own refusal, at the ask or at the approval.
    #[error(transparent)]
    Member(SpaceMemberError),
    #[error("Knowledge name is already in use")]
    NameTaken,
    /// The person's own approval over a channel that isn't their browser; nothing was recorded.
    #[error("{}", .0.detail)]
    NeedsClick(StepUpWait),
    /// No page of this server could approve what was asked, so nothing was asked.
    #[error("{0}")]
    NoApprovalPage(String),
    #[error("{0}")]
    NotDecider(String),
    #[error("Request not found")]
    NotFound,
    #[error("Needs redoing · the entry changed since{}.", written_for.map(|v| format!(" (written for version {v})")).unwrap_or_default())]
    Outdated { written_for: Option<i64> },
    #[error(
        "{}",
        if *agent_proposed {
            "Your agent proposed this, so an owner or admin approves it"
        } else {
            "You proposed this, so an owner or admin approves it"
        }
    )]
    OwnParty { agent_proposed: bool },
    #[error("What taking back the {noun} does changed; read the new preview, then confirm.")]
    PreviewChanged {
        noun: &'static str,
        preview: Vec<String>,
    },
    #[error("Proposal changed since you opened it.")]
    ProposalChanged { proposal: Box<KnowledgeProposal> },
    #[error("Entry was removed.")]
    ProposalStale,
    #[error("{0}")]
    RelayNotAllowed(String),
    #[error("{detail}")]
    RuleStepUpRelay {
        request_id: Uuid,
        tool_name: String,
        detail: String,
    },
    /// A control operation's own refusal, at the ask or at the approval.
    #[error(transparent)]
    Space(#[from] SpaceError),
    #[error("The request’s attached spaces changed while the operation was being planned")]
    StalePlan,
    #[error(transparent)]
    Task(#[from] TaskAccessError),
    #[error("{field} has {} characters; the limit is {}.", super::format_count(*actual), super::format_count(*limit))]
    TooManyCharacters {
        field: &'static str,
        actual: usize,
        limit: usize,
    },
    #[error("{detail}")]
    Validation { field: &'static str, detail: String },
    #[error("{0}")]
    VersionChanged(String),
    #[error("{0}")]
    Withdrawn(String),
}

impl PersonRequestError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::ConfirmRequired { .. } => "validation.failed",
            Self::PreviewChanged { .. } => "request.preview_changed",
            Self::AlreadyDecided(_) => "request.already_decided",
            Self::AlreadyStale(_) => "request.already_stale",
            Self::BrowserOnly | Self::NeedsClick(_) => "caller.browser_only",
            Self::NoApprovalPage(_) => "server.feature_unsupported",
            Self::NotDecider(_) => "request.not_decider",
            Self::RelayNotAllowed(_) | Self::RuleStepUpRelay { .. } => "request.relay_not_allowed",
            Self::TooManyCharacters { .. } | Self::Validation { .. } => "validation.failed",
            Self::VersionChanged(_) => "request.version_changed",
            Self::InvalidProposal => "validation.failed",
            Self::Withdrawn(_) => "request.already_withdrawn",
            Self::AmbiguousKey => "request.invalid_query",
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Decided => "person_request.decided",
            Self::Input(_) | Self::EmptyBatch => "request.invalid_body",
            Self::InvalidCursor | Self::InvalidFilter | Self::InvalidPageSize(_) => {
                "request.invalid_query"
            }
            Self::Knowledge(error) => error.code(),
            Self::Member(error) => error.code(),
            Self::NameTaken => "knowledge.name_taken",
            Self::NotFound => "person_request.not_found",
            Self::Outdated { .. } => "knowledge.proposal_out_of_date",
            Self::ProposalChanged { .. } => "knowledge.proposal_changed",
            Self::ProposalStale => "knowledge.proposal_stale",
            Self::Space(error) => error.code(),
            Self::StalePlan => "server.timeout",
            Self::InvalidHash | Self::InvalidDuplicateOf | Self::InvalidReason => {
                "validation.failed"
            }
            Self::OwnParty { .. } => "person_request.own_party",
            Self::Task(error) => error.code(),
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::AmbiguousKey => {
                message!(messages, "request-invalid-query-ambiguous-request")
            }
            Self::BrowserOnly => message!(messages, "core-caller-browser-only-request-pick"),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::InvalidHash => message!(messages, "core-validation-failed-proposal-hash"),
            Self::InvalidPageSize(error) => error.message(),
            Self::InvalidProposal => message!(messages, "core-validation-failed-invalid-proposal"),
            Self::Member(error) => error.message(),
            Self::Space(error) => error.message(),
            Self::Task(error) => error.message(),
            Self::AlreadyDecided(_)
            | Self::AlreadyStale(_)
            | Self::ConfirmRequired { .. }
            | Self::Decided
            | Self::EmptyBatch
            | Self::Input(_)
            | Self::InvalidCursor
            | Self::InvalidDuplicateOf
            | Self::InvalidFilter
            | Self::InvalidReason
            | Self::Knowledge(_)
            | Self::NameTaken
            | Self::NeedsClick(_)
            | Self::NoApprovalPage(_)
            | Self::NotDecider(_)
            | Self::NotFound
            | Self::Outdated { .. }
            | Self::OwnParty { .. }
            | Self::PreviewChanged { .. }
            | Self::ProposalChanged { .. }
            | Self::ProposalStale
            | Self::RelayNotAllowed(_)
            | Self::RuleStepUpRelay { .. }
            | Self::StalePlan
            | Self::TooManyCharacters { .. }
            | Self::Validation { .. }
            | Self::VersionChanged(_)
            | Self::Withdrawn(_) => self.to_string().into(),
        }
    }
}

impl From<SpaceMemberError> for PersonRequestError {
    fn from(error: SpaceMemberError) -> Self {
        match error {
            // The write reruns on a stale plan, which only this variant asks for.
            SpaceMemberError::Access(SpaceAccessError::StalePlan) => Self::StalePlan,
            error => Self::Member(error),
        }
    }
}

impl From<KnowledgeError> for PersonRequestError {
    fn from(error: KnowledgeError) -> Self {
        match error {
            KnowledgeError::NameTaken { .. } => Self::NameTaken,
            error => Self::Knowledge(error),
        }
    }
}

pub(super) fn clean_rationale(
    caller: &Caller,
    rationale: Option<String>,
    sanitizer: &mut TextSanitizer,
    location: &str,
) -> Result<Option<String>, KnowledgeInputError> {
    match (caller.is_agent(), rationale) {
        (false, Some(_)) => Err(KnowledgeInputError::NotAccepted("rationale")),
        (false, None) => Ok(None),
        (true, None) => Err(KnowledgeInputError::Empty("rationale")),
        (true, Some(mut value)) => {
            sanitizer.clean(&mut value, location);
            validate_rationale(&value).map(Some)
        }
    }
}
