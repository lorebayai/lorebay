use sea_orm::DbErr;
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::{
    CallerError, KnowledgeChanges, KnowledgeError, KnowledgeInputError, NewKnowledgeEntry,
    PageSizeError, SpaceAccessError, TaskAccessError, TaskKeyword, TaskTarget,
    VersionedKnowledgeTarget,
};

use super::knowledge_input::validate_rationale;
use crate::{Caller, TextSanitizer};

pub const PERSON_REQUEST_REASON_MAX_CHARACTERS: usize = 2000;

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

#[derive(Clone, Debug)]
pub struct PersonRequestRejection {
    pub(super) reason: String,
    pub(super) revision: i64,
}

impl PersonRequestRejection {
    pub fn new(reason: String, revision: i64) -> Result<Self, PersonRequestError> {
        if reason.trim().is_empty()
            || reason.contains('\0')
            || reason.chars().count() > PERSON_REQUEST_REASON_MAX_CHARACTERS
        {
            return Err(PersonRequestError::InvalidReason);
        }
        if revision < 1 {
            return Err(PersonRequestError::InvalidRevision);
        }
        Ok(Self { reason, revision })
    }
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
    #[error("More than one space has a request with this key. Open it by space or request ID.")]
    AmbiguousKey,
    #[error("Open this request in a browser to hold or undo a pick.")]
    BrowserOnly,
    #[error(transparent)]
    Caller(#[from] CallerError),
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
    #[error(
        "Expected a valid status, a keyword of 1 to 200 characters without NUL bytes, and space and agent filters without NUL bytes."
    )]
    InvalidFilter,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("Select one of this request's open proposals.")]
    InvalidProposal,
    #[error("Provide a reason of 1 to 2000 characters without NUL bytes.")]
    InvalidReason,
    #[error("Provide a positive revision.")]
    InvalidRevision,
    #[error(transparent)]
    Knowledge(KnowledgeError),
    #[error("Knowledge name is already in use")]
    NameTaken,
    #[error("{0}")]
    NotDecider(String),
    #[error("Request not found")]
    NotFound,
    #[error("Request is outdated; revise it before approval")]
    Outdated,
    #[error("A contributor cannot approve their own party's request")]
    OwnParty,
    #[error("Request revision changed; read it before deciding again")]
    RevisionChanged,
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
            Self::AlreadyDecided(_) => "request.already_decided",
            Self::AlreadyStale(_) => "request.already_stale",
            Self::BrowserOnly => "caller.browser_only",
            Self::NotDecider(_) => "request.not_decider",
            Self::TooManyCharacters { .. } | Self::Validation { .. } => "validation.failed",
            Self::VersionChanged(_) => "request.version_changed",
            Self::InvalidProposal => "validation.failed",
            Self::Withdrawn(_) => "request.already_withdrawn",
            Self::AmbiguousKey => "request.invalid_query",
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Decided => "person_request.decided",
            Self::Input(_) | Self::EmptyBatch | Self::InvalidReason | Self::InvalidRevision => {
                "request.invalid_body"
            }
            Self::InvalidCursor | Self::InvalidFilter | Self::InvalidPageSize(_) => {
                "request.invalid_query"
            }
            Self::Knowledge(error) => error.code(),
            Self::NameTaken => "knowledge.name_taken",
            Self::NotFound => "person_request.not_found",
            Self::Outdated => "person_request.outdated",
            Self::RevisionChanged => "person_request.revision_changed",
            Self::OwnParty => "person_request.own_party",
            Self::Task(error) => error.code(),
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
