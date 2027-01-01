use crate::{OverLimit, TaskTextError};
use lorebay_messages::{Message, Value, message};
use lorebay_problem::Problem;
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
    #[builder(default = None)]
    pub goal: Option<super::goals::ProposedGoalFields>,
    pub proposal_id: String,
    pub changes: Option<KnowledgeChanges>,
    pub rationale: Option<String>,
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
                detail: message!(messages, "core-validation-failed-request-decline-reason"),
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
        if text
            .as_ref()
            .is_some_and(|text| text.trim().is_empty() || text.contains('\0'))
        {
            return Err(PersonRequestError::InvalidReason(None));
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
    #[error(transparent)]
    AgentFile(#[from] super::AgentFileError),
    #[error("{}", self.message().english())]
    AlreadyDecided(Message),
    #[error("{}", self.message().english())]
    AlreadyStale(Message),
    #[error("{}", self.message().english())]
    AlreadyVoided,
    #[error("{}", self.message().english())]
    AmbiguousKey,
    #[error("{}", self.message().english())]
    BatchNotViewed { viewed: u64, of: u64 },
    #[error("{}", self.message().english())]
    BrowserOnly,
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{}", self.message().english())]
    ConfirmRequired {
        noun: Message,
        preview: Vec<Message>,
    },
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{}", self.message().english())]
    Decided,
    #[error("{}", self.message().english())]
    EmptyBatch,
    #[error("{}", self.message().english())]
    GoalStateInvalid(Message),
    #[error("The goal proposal changed to version {current}.")]
    GoalVersionChanged { current: i64 },
    #[error("{}", self.message().english())]
    HeldChanged(Message),
    #[error(transparent)]
    Input(#[from] KnowledgeInputError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidCursor,
    #[error("{}", self.message().english())]
    InvalidDuplicateOf,
    #[error("{}", self.message().english())]
    InvalidFilter,
    #[error("{}", self.message().english())]
    InvalidHash,
    #[error("{}", self.message().english())]
    InvalidOptionLabel { index: usize },
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error("{}", self.message().english())]
    InvalidProposal,
    #[error("{}", self.message().english())]
    InvalidReason(Option<crate::OverLimit>),
    #[error("{}", self.message().english())]
    KeywordTooLong(OverLimit),
    #[error(transparent)]
    Knowledge(KnowledgeError),
    #[error("{}", self.message().english())]
    LeavePreviewChanged {
        detail: Message,
        preview: Vec<Message>,
    },
    /// A member change's own refusal, at the ask or at the approval.
    #[error(transparent)]
    Member(SpaceMemberError),
    #[error("{}", self.message().english())]
    NameTaken,
    /// The person's own approval over a channel that isn't their browser; nothing was recorded.
    #[error("{}", self.message().english())]
    NeedsClick(Box<StepUpWait>),
    /// No page of this server could approve what was asked, so nothing was asked.
    #[error("{}", self.message().english())]
    NoApprovalPage(Message),
    #[error("{}", self.message().english())]
    NotDecider(Message),
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    Outdated { written_for: Option<i64> },
    #[error("{}", self.message().english())]
    OwnParty { agent_proposed: bool },
    #[error("{}", self.message().english())]
    PreviewChanged {
        noun: Message,
        preview: Vec<Message>,
    },
    /// A server layer's operation's own refusal, answered as it stands.
    #[error("{}", self.message().english())]
    Problem(Box<Problem>),
    #[error("{}", self.message().english())]
    ProposalChanged {
        proposal: Box<KnowledgeProposal>,
        difference: Vec<String>,
    },
    #[error("{}", self.message().english())]
    ProposalStale,
    #[error("{}", self.message().english())]
    RelayNotAllowed(Message),
    #[error("{}", self.message().english())]
    RevisionNeedsContent { current_version: i64 },
    #[error("{}", self.message().english())]
    RuleStepUpRelay {
        request_id: Uuid,
        tool_name: String,
        detail: Message,
    },
    /// A control operation's own refusal, at the ask or at the approval.
    #[error(transparent)]
    Space(#[from] SpaceError),
    #[error("The request’s attached spaces changed while the operation was being planned")]
    StalePlan,
    #[error("{}", self.message().english())]
    StepUpRequired,
    #[error(transparent)]
    Task(#[from] TaskAccessError),
    #[error("{}", self.message().english())]
    TooManyCharacters {
        field: &'static str,
        actual: usize,
        limit: usize,
    },
    #[error("{}", self.message().english())]
    Validation {
        field: &'static str,
        detail: Message,
    },
    #[error("{}", self.message().english())]
    VersionChanged(Message),
    #[error("{}", self.message().english())]
    Withdrawn(Message),
    #[error("{}", self.message().english())]
    WordsRemoved(Message),
}

impl PersonRequestError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::KeywordTooLong(_) => "request.invalid_query",
            Self::ConfirmRequired { .. } => "validation.failed",
            Self::LeavePreviewChanged { .. } | Self::PreviewChanged { .. } => {
                "request.preview_changed"
            }
            Self::AlreadyDecided(_) => "request.already_decided",
            Self::AlreadyStale(_) => "request.already_stale",
            Self::BatchNotViewed { .. } => "knowledge.batch_not_viewed",
            Self::HeldChanged(_) => "request.held_changed",
            Self::BrowserOnly | Self::NeedsClick(_) => "caller.browser_only",
            Self::NoApprovalPage(_) => "server.feature_unsupported",
            Self::NotDecider(_) => "request.not_decider",
            Self::RelayNotAllowed(_) | Self::RuleStepUpRelay { .. } => "request.relay_not_allowed",
            Self::InvalidOptionLabel { .. }
            | Self::TooManyCharacters { .. }
            | Self::Validation { .. } => "validation.failed",
            Self::VersionChanged(_) => "request.version_changed",
            Self::InvalidProposal => "validation.failed",
            Self::Withdrawn(_) => "request.already_withdrawn",
            Self::WordsRemoved(_) => "request.words_removed",
            Self::AmbiguousKey => "request.invalid_query",
            Self::Problem(problem) => problem.code.code,
            Self::Access(error) => error.code(),
            Self::AgentFile(error) => error.code(),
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
            Self::NotFound | Self::AlreadyVoided => "person_request.not_found",
            Self::Outdated { .. } | Self::RevisionNeedsContent { .. } => {
                "knowledge.proposal_out_of_date"
            }
            Self::ProposalChanged { .. } => "knowledge.proposal_changed",
            Self::GoalStateInvalid(_) => "goal.state_invalid",
            Self::GoalVersionChanged { .. } => "goal.version_changed",
            Self::ProposalStale => "knowledge.proposal_stale",
            Self::Space(error) => error.code(),
            Self::StalePlan => "server.timeout",
            Self::StepUpRequired => "knowledge.step_up_required",
            Self::InvalidHash | Self::InvalidDuplicateOf | Self::InvalidReason(_) => {
                "validation.failed"
            }
            Self::OwnParty { .. } => "person_request.own_party",
            Self::Task(error) => error.code(),
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm a variant, so none is missed"
    )]
    pub fn message(&self) -> Message {
        match self {
            Self::KeywordTooLong(length) => TaskTextError::TooLong(*length).message(),
            Self::Access(error) => error.message(),
            Self::AgentFile(error) => error.message(),
            Self::AlreadyDecided(detail)
            | Self::AlreadyStale(detail)
            | Self::GoalStateInvalid(detail)
            | Self::HeldChanged(detail)
            | Self::NoApprovalPage(detail)
            | Self::NotDecider(detail)
            | Self::RelayNotAllowed(detail)
            | Self::RuleStepUpRelay { detail, .. }
            | Self::Validation { detail, .. }
            | Self::VersionChanged(detail)
            | Self::Withdrawn(detail)
            | Self::WordsRemoved(detail) => detail.clone(),
            Self::AmbiguousKey => {
                message!(messages, "request-invalid-query-ambiguous-request")
            }
            Self::BatchNotViewed { viewed, of } => {
                let count = |value: u64| Value::Count(i64::try_from(value).unwrap_or(i64::MAX));
                message!(
                    messages,
                    "core-knowledge-batch-not-viewed",
                    viewed = count(*viewed),
                    of = count(*of)
                )
            }
            Self::BrowserOnly => message!(messages, "core-caller-browser-only-request-pick"),
            Self::Caller(error) => error.message(),
            Self::ConfirmRequired { noun, .. } => message!(
                messages,
                "core-validation-failed-take-back-confirm",
                noun = Value::Message(noun.clone())
            ),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Decided => message!(messages, "request-already-decided"),
            Self::EmptyBatch => message!(messages, "request-invalid-body-empty-batch"),
            Self::Input(error) => error.message(),
            Self::InvalidCursor => message!(messages, "request-invalid-query-invalid-cursor"),
            Self::InvalidDuplicateOf => message!(messages, "core-validation-failed-duplicate-of"),
            Self::InvalidFilter => message!(messages, "request-invalid-query-request-filter"),
            Self::InvalidHash => message!(messages, "core-validation-failed-proposal-hash"),
            Self::InvalidOptionLabel { index } => message!(
                messages,
                "core-validation-failed-blank-field",
                field = Value::Text(format!("options[{index}].label"))
            ),
            Self::InvalidPageSize(error) => error.message(),
            Self::InvalidProposal => message!(messages, "core-validation-failed-invalid-proposal"),
            Self::InvalidReason(Some(length)) => crate::TaskTextError::TooLong(*length).message(),
            Self::InvalidReason(None) => message!(messages, "core-validation-failed-decline-text"),
            Self::Knowledge(error) => error.message(),
            Self::Member(error) => error.message(),
            Self::NameTaken => message!(messages, "knowledge-name-taken"),
            Self::NeedsClick(wait) => wait.detail.clone(),
            Self::NotFound | Self::AlreadyVoided => message!(messages, "person-request-not-found"),
            Self::Outdated { written_for: None } => {
                message!(messages, "knowledge-proposal-out-of-date")
            }
            Self::Outdated {
                written_for: Some(version),
            } => message!(
                messages,
                "knowledge-proposal-out-of-date-version",
                version = Value::Count(*version)
            ),
            Self::OwnParty {
                agent_proposed: false,
            } => message!(messages, "core-access-role-not-allowed-own-proposal"),
            Self::OwnParty {
                agent_proposed: true,
            } => message!(messages, "core-access-role-not-allowed-own-proposal-agent"),
            Self::LeavePreviewChanged { detail, .. } => detail.clone(),
            Self::Problem(problem) => problem.detail.clone(),
            Self::PreviewChanged { noun, .. } => message!(
                messages,
                "request-preview-changed",
                noun = Value::Message(noun.clone())
            ),
            Self::ProposalChanged { .. } => message!(messages, "knowledge-proposal-changed"),
            Self::GoalVersionChanged { current } => message!(
                messages,
                "goal-change-version-changed",
                version = Value::Count(*current)
            ),
            Self::ProposalStale => message!(messages, "knowledge-proposal-stale"),
            Self::RevisionNeedsContent { current_version } => message!(
                messages,
                "knowledge-proposal-revise-needs-content",
                version = Value::Count(*current_version)
            ),
            Self::Space(error) => error.message(),
            Self::StalePlan => message!(messages, "core-server-timeout-stale-plan"),
            Self::StepUpRequired => message!(messages, "core-knowledge-step-up-required"),
            Self::Task(error) => error.message(),
            Self::TooManyCharacters {
                field,
                actual,
                limit,
            } => {
                let number = |count: usize| Value::Number(i64::try_from(count).unwrap_or(i64::MAX));
                message!(
                    messages,
                    "core-validation-failed-field-too-long",
                    field = Value::Text((*field).to_owned()),
                    actual = number(*actual),
                    limit = number(*limit)
                )
            }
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
    limit: usize,
) -> Result<Option<String>, KnowledgeInputError> {
    match (caller.is_agent(), rationale) {
        (false, Some(_)) => Err(KnowledgeInputError::NotAccepted("rationale")),
        (false, None) => Ok(None),
        (true, None) => Err(KnowledgeInputError::Empty("rationale")),
        (true, Some(mut value)) => {
            sanitizer.clean(&mut value, location);
            crate::check_length(&value, limit).map_err(|length| {
                KnowledgeInputError::TooManyCharacters {
                    field: "rationale",
                    actual: length.actual,
                    limit: length.limit,
                }
            })?;
            validate_rationale(&value).map(Some)
        }
    }
}
