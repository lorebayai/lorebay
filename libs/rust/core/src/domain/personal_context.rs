use std::collections::HashSet;
use std::fmt::Write as _;

use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_messages::{Catalogs, Locale, Message, Value, message};
use lorebay_storage::{
    ErasureRegistry, PurgeClass, Scope, ScopeKind, StorageError, covering_tombstones,
};
use lorebay_types::Secret;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SpaceError;
use super::knowledge_input::{
    check_knowledge_length, derive_knowledge_title, validate_new_knowledge_path,
};
use super::personal_context_erasure::{
    PersonalContextScope, delete_proposal_row, erase_personal_context,
};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, check_space_membership,
    refuse_membership,
};
use super::stored::{stored_id, stored_time};
use super::tenants::{TenantError, lock_tenant_for_write};
use super::{
    CallerError, KnowledgeError, KnowledgeInputError, NewKnowledgeEntry, PersonRequestContent,
    SubmittedPersonRequest, validate_agent_session_key,
};
use crate::entity::{
    member, space, space_person, space_personal_context as doc,
    space_personal_context_proposal as proposal,
};
use crate::messages;
use crate::operation::OperationAccess;
use crate::repository::{
    KnowledgeRepository, MemberRepository, PersonRepository, PersonalContextRepository,
    SpaceRepository,
};
use crate::text_safety::{
    PersonalContextTextError, append_warnings, capped_removed, check_personal_context_selection,
    clean_personal_context_with, normalize_line_endings, sanitize_personal_context_summary,
    split_lines_lf, summary_range_message, summary_removal_warnings,
};
use crate::{
    CallTarget, Caller, IneligibleReason, LibraryState, OperationHandle, PersonalContextAccess,
    PersonalContextVendor, PersonalContextWriter, Refusal, RefusalKind, RemovedTextItem,
    SanitizedPersonalContext, Write, WriteOperation, space_of_target,
};

pub use lorebay_types::PERSONAL_CONTEXT_DISCLOSURE;

pub const FORBIDDEN_PERSONAL_CONTEXT_SELECTORS: [&str; 10] = [
    "person",
    "person_id",
    "sponsor",
    "sponsor_id",
    "owner",
    "owner_id",
    "author",
    "author_id",
    "destination_space",
    "destination_space_id",
];

const DISALLOWED_SHARE_PROPOSAL_FIELDS: [&str; 13] = [
    "body",
    "content",
    "attachments",
    "files",
    "rationale",
    "task",
    "task_id",
    "rule",
    "name",
    "entry",
    "entry_id",
    "target_path",
    "target_key",
];

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PersonalContextError {
    #[error(transparent)]
    Access(SpaceAccessError),
    #[error("{}", self.message().english())]
    Archived(Message),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{}", self.message().english())]
    ConfirmRequired(PersonalContextDeletePreview),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{}", detail.english())]
    Held { detail: Message, reason: String },
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Knowledge(#[from] KnowledgeError),
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    PathTaken { path: String },
    #[error("{}", self.message().english())]
    ProposalNotFound,
    #[error("{}", self.message().english())]
    ProposalPending { person: String, space: String },
    #[error("{}", self.message().english())]
    RevisionChanged,
    #[error("{}", self.message().english())]
    ShareConfirmRequired(Box<PersonalContextSharePreview>),
    #[error("{}", self.message().english())]
    Validation {
        code: &'static str,
        detail: Message,
        field: &'static str,
        removed: Vec<RemovedTextItem>,
    },
}

/// Authorized private context attached to a delivered Part 5 block.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextDelivery {
    pub heading: String,
    pub guidance: String,
    pub text: Secret<String>,
    pub revision: String,
    pub writer: PersonalContextWriter,
    pub updated_at: ApiTime,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextApprover {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextProposal {
    pub created_at: ApiTime,
    pub id: String,
    pub revision: String,
    pub text: String,
    pub writer: PersonalContextWriter,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextDeletePreview {
    pub effect: Message,
    pub space: String,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposeKnowledgeFromPersonalContextInput {
    #[builder(default = false)]
    pub confirm: bool,
    #[builder(default = None)]
    pub first_line: Option<i64>,
    #[builder(default = None)]
    pub last_line: Option<i64>,
    #[builder(default = None)]
    pub path: Option<String>,
    #[builder(default = None)]
    pub revision: Option<String>,
    #[builder(default = Vec::new())]
    pub selectors: Vec<String>,
    #[builder(default = None)]
    pub summary: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextSharePreview {
    pub audience: Message,
    pub body: String,
    pub name: String,
    pub path: String,
    pub removed: Vec<RemovedTextItem>,
    pub summary: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GetPersonalContextResult {
    pub approved_by: Option<PersonalContextApprover>,
    pub disclosure: String,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposals: Option<Vec<PersonalContextProposal>>,
    pub revision: String,
    #[builder(default = String::new())]
    #[serde(skip_serializing)]
    pub space_name: String,
    pub text: Option<String>,
    pub updated_at: Option<ApiTime>,
    pub writer: Option<PersonalContextWriter>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetPersonalContextInput {
    #[builder(default = None)]
    pub proposal_id: Option<String>,
    #[builder(default = None)]
    pub revision: Option<String>,
    #[builder(default = Vec::new())]
    pub selectors: Vec<String>,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SetPersonalContextResult {
    pub approved_by: Option<PersonalContextApprover>,
    pub changed: bool,
    #[builder(default = None)]
    #[serde(skip_serializing)]
    pub erasure_entry_id: Option<Uuid>,
    pub outcome: &'static str,
    pub removed: Vec<RemovedTextItem>,
    pub revision: String,
    #[builder(default = String::new())]
    #[serde(skip_serializing)]
    pub space_name: String,
    pub updated_at: ApiTime,
    pub writer: PersonalContextWriter,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeletePersonalContextInput {
    #[builder(default = false)]
    pub confirm: bool,
    #[builder(default = None)]
    pub revision: Option<String>,
    #[builder(default = Vec::new())]
    pub selectors: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeletePersonalContextResult {
    #[serde(skip_serializing)]
    pub erasure_entry_id: Uuid,
    pub outcome: &'static str,
    pub revision: String,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposePersonalContextInput {
    #[builder(default = None)]
    pub revision: Option<String>,
    #[builder(default = Vec::new())]
    pub selectors: Vec<String>,
    pub text: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ProposePersonalContextResult {
    pub current_text: Option<String>,
    pub disclosure: String,
    pub outcome: &'static str,
    pub proposal: PersonalContextProposal,
    pub removed: Vec<RemovedTextItem>,
    pub revision: String,
    #[builder(default = String::new())]
    #[serde(skip_serializing)]
    pub space_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DecidePersonalContextProposalInput {
    pub proposal_id: String,
    #[builder(default = None)]
    pub revision: Option<String>,
    #[builder(default = Vec::new())]
    pub selectors: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ApprovePersonalContextProposalResult {
    pub approved_by: PersonalContextApprover,
    #[serde(skip_serializing)]
    pub erasure_entry_id: Uuid,
    pub outcome: &'static str,
    pub revision: String,
    pub updated_at: ApiTime,
    pub writer: PersonalContextWriter,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeclinePersonalContextProposalResult {
    #[serde(skip_serializing)]
    pub erasure_entry_id: Uuid,
    pub outcome: &'static str,
    pub revision: String,
}

impl PersonalContextError {
    /// The refusal's words; empty for failures answered as server errors.
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Archived(detail) => detail.clone(),
            Self::Caller(error) => error.message(),
            Self::ConfirmRequired(_) => {
                message!(
                    messages,
                    "core-validation-failed-personal-context-confirm-delete"
                )
            }
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Held { detail, .. } => detail.clone(),
            Self::Knowledge(error) => error.message(),
            Self::NotFound => message!(messages, "core-not-found-generic"),
            Self::PathTaken { path } => message!(
                messages,
                "knowledge-path-taken",
                path = Value::Text(path.clone()),
            ),
            Self::ProposalNotFound => {
                message!(messages, "core-not-found-generic-personal-context-proposal")
            }
            Self::ProposalPending { person, space } => message!(
                messages,
                "knowledge-context-proposal-pending",
                person = Value::Text(person.clone()),
                space = Value::Text(space.clone()),
            ),
            Self::RevisionChanged => message!(messages, "knowledge-context-changed"),
            Self::ShareConfirmRequired(_) => {
                message!(
                    messages,
                    "core-validation-failed-personal-context-confirm-share"
                )
            }
            Self::Validation { detail, .. } => detail.clone(),
        }
    }

    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Archived(_) => ARCHIVED_CODE,
            Self::Caller(error) => error.code(),
            Self::ConfirmRequired(_) | Self::ShareConfirmRequired(_) | Self::Validation { .. } => {
                VALIDATION_FAILED_CODE
            }
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Held { .. } => HELD_CODE,
            Self::Knowledge(error) => error.code(),
            Self::NotFound | Self::ProposalNotFound => NOT_FOUND_CODE,
            Self::PathTaken { .. } => PATH_TAKEN_CODE,
            Self::ProposalPending { .. } => PROPOSAL_PENDING_CODE,
            Self::RevisionChanged => CONTEXT_CHANGED_CODE,
        }
    }
}

impl From<SpaceAccessError> for PersonalContextError {
    fn from(error: SpaceAccessError) -> Self {
        match error {
            SpaceAccessError::Caller(error) => Self::Caller(error),
            SpaceAccessError::Database(error) => Self::Database(error),
            SpaceAccessError::Internal(error) => Self::Internal(error),
            SpaceAccessError::Held { reason, sentence } => Self::Held {
                reason,
                detail: sentence,
            },
            SpaceAccessError::NotFound | SpaceAccessError::Tenant(TenantError::NotFound) => {
                Self::NotFound
            }
            other => Self::Access(other),
        }
    }
}

impl From<TenantError> for PersonalContextError {
    fn from(error: TenantError) -> Self {
        match error {
            TenantError::Caller(error) => Self::Caller(error),
            TenantError::Database(error) => Self::Database(error),
            TenantError::Internal(error) => Self::Internal(error),
            TenantError::NotFound => Self::NotFound,
            other => Self::Access(other.into()),
        }
    }
}

impl From<StorageError> for PersonalContextError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::ScopeErased(_) => Self::NotFound,
            other => Self::Internal(other.into()),
        }
    }
}

impl From<PersonalContextError> for SpaceError {
    fn from(error: PersonalContextError) -> Self {
        match error {
            PersonalContextError::Access(error) => Self::Access(error),
            PersonalContextError::Caller(error) => Self::Caller(error),
            PersonalContextError::Database(error) => Self::Database(error),
            PersonalContextError::Internal(error) => Self::Internal(error),
            PersonalContextError::Held { reason, detail } => Self::Access(SpaceAccessError::Held {
                reason,
                sentence: detail,
            }),
            PersonalContextError::NotFound | PersonalContextError::ProposalNotFound => {
                Self::Access(SpaceAccessError::NotFound)
            }
            other => Self::Internal(anyhow::Error::new(other)),
        }
    }
}

/// The save disclosure in the person's language, with the English catalog as fallback.
pub fn personal_context_disclosure(locale: Locale) -> String {
    message!(messages, "personal-context-save-disclosure")
        .render(&locale)
        .unwrap_or_default()
}

/// Rejects the exact ten person/owner/author/destination selector keys defined by the Personal context contract.
pub fn validate_personal_context_selectors<'a, I>(keys: I) -> Result<(), PersonalContextError>
where
    I: IntoIterator<Item = &'a str>,
{
    for key in keys {
        if let Some(&field) = FORBIDDEN_PERSONAL_CONTEXT_SELECTORS
            .iter()
            .find(|&&forbidden| forbidden == key)
        {
            return Err(validation_error(
                field,
                "invalid",
                message!(
                    messages,
                    "core-validation-failed-personal-context-owner-selector"
                ),
            ));
        }
    }
    Ok(())
}

/// Reads the caller's own Personal context for a space.
pub async fn get_personal_context(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<GetPersonalContextResult, PersonalContextError> {
    get_personal_context_with_selectors(state, caller, space, &[]).await
}

/// Reads the caller's own Personal context after validating any raw request selector keys.
pub async fn get_personal_context_with_selectors(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    selectors: &[String],
) -> Result<GetPersonalContextResult, PersonalContextError> {
    validate_agent_session_key(caller.agent_session_key.as_deref())?;
    state
        .run_read(
            caller,
            "get_personal_context",
            CallTarget::Space(space),
            async |handle| {
                let authorized = check_personal_context_access(
                    state,
                    OperationAccess::Read(handle),
                    caller,
                    space,
                    PersonalContextAction::Read,
                )
                .await?;
                validate_personal_context_selectors(selectors.iter().map(String::as_str))?;
                check_personal_context_space_state(
                    &authorized.space,
                    caller,
                    PersonalContextAction::Read,
                )?;
                read_personal_context_in(state, handle.transaction(), caller, authorized).await
            },
        )
        .await
}

/// Directly saves Personal context for a person or personal agent; identical sanitized text succeeds as a no-op.
pub async fn set_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: SetPersonalContextInput,
) -> Result<SetPersonalContextResult, PersonalContextError> {
    let authorized = begin_personal_context_mutation(
        write,
        caller,
        (
            space,
            WriteOperation::SetPersonalContext,
            PersonalContextAction::Set,
        ),
        &input.selectors,
    )
    .await?;
    if !caller.is_agent() && input.proposal_id.is_some() {
        let person = active_person(write.transaction(), caller).await?;
        return Err(validation_error(
            "proposal_id",
            "invalid",
            exact_suggestion_message(&person.name),
        ));
    }
    let revision = require_revision(input.revision.as_deref())?;
    check_personal_context_space_state(&authorized.space, caller, PersonalContextAction::Set)?;
    let raw_normalized = normalize_line_endings(&input.text);
    let locked = lock_personal_context_state(
        write,
        caller,
        authorized.space.id,
        PersonalContextAction::Set,
    )
    .await?;
    apply_set_personal_context(
        write,
        caller,
        locked,
        (&revision, input.proposal_id, raw_normalized, input.text),
    )
    .await
}

/// Suggests a private Personal context update on behalf of the sponsoring person.
pub async fn propose_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: ProposePersonalContextInput,
) -> Result<ProposePersonalContextResult, PersonalContextError> {
    let (authorized, revision) = prepare_personal_context_write(
        write,
        caller,
        (
            space,
            WriteOperation::ProposePersonalContext,
            PersonalContextAction::Propose,
        ),
        (&input.selectors, input.revision.as_deref()),
    )
    .await?;
    let locked = lock_personal_context_state(
        write,
        caller,
        authorized.space.id,
        PersonalContextAction::Propose,
    )
    .await?;
    apply_propose_personal_context(write, caller, locked, (&revision, input.text)).await
}

/// Approves a pending private proposal, replaces the saved document, and retires the prior revision.
pub async fn approve_personal_context_proposal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: DecidePersonalContextProposalInput,
) -> Result<ApprovePersonalContextProposalResult, PersonalContextError> {
    let (authorized, revision) = prepare_personal_context_write(
        write,
        caller,
        (
            space,
            WriteOperation::ApprovePersonalContextProposal,
            PersonalContextAction::ApproveProposal,
        ),
        (&input.selectors, input.revision.as_deref()),
    )
    .await?;
    let locked = lock_personal_context_state(
        write,
        caller,
        authorized.space.id,
        PersonalContextAction::ApproveProposal,
    )
    .await?;
    apply_approve_personal_context_proposal(write, locked, (&revision, &input.proposal_id)).await
}

/// Declines a pending private proposal immediately and records its erasure tombstone.
pub async fn decline_personal_context_proposal(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: DecidePersonalContextProposalInput,
) -> Result<DeclinePersonalContextProposalResult, PersonalContextError> {
    let (authorized, revision) = prepare_personal_context_write(
        write,
        caller,
        (
            space,
            WriteOperation::DeclinePersonalContextProposal,
            PersonalContextAction::DeclineProposal,
        ),
        (&input.selectors, input.revision.as_deref()),
    )
    .await?;
    let locked = lock_personal_context_state(
        write,
        caller,
        authorized.space.id,
        PersonalContextAction::DeclineProposal,
    )
    .await?;
    apply_decline_personal_context_proposal(write, locked, (&revision, &input.proposal_id)).await
}

/// Verifies Personal context access for sharing lines to Knowledge before request parsing or replay.
pub async fn authorize_personal_context_propose_repeat(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
) -> Result<(), PersonalContextError> {
    validate_agent_session_key(caller.agent_session_key.as_deref())?;
    state
        .run_read(
            caller,
            WriteOperation::SubmitPersonRequest,
            CallTarget::Space(space),
            async |handle| {
                check_personal_context_access(
                    state,
                    OperationAccess::Read(handle),
                    caller,
                    space,
                    PersonalContextAction::ProposeKnowledge,
                )
                .await
                .map(|_| ())
            },
        )
        .await
}

/// Previews or opens an ordinary Knowledge Proposal request from selected lines of the caller's Personal context.
pub async fn propose_knowledge_from_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: ProposeKnowledgeFromPersonalContextInput,
) -> Result<SubmittedPersonRequest, PersonalContextError> {
    let authorized = begin_personal_context_mutation(
        write,
        caller,
        (
            space,
            WriteOperation::SubmitPersonRequest,
            PersonalContextAction::ProposeKnowledge,
        ),
        &input.selectors,
    )
    .await?;
    validate_propose_knowledge_selectors(&input.selectors)?;
    let revision = require_revision(input.revision.as_deref())?;
    check_personal_context_space_state(
        &authorized.space,
        caller,
        PersonalContextAction::ProposeKnowledge,
    )?;
    let locked =
        lock_personal_context_promotion_state(write, caller, authorized.space.id, input.confirm)
            .await?;
    apply_propose_knowledge_from_personal_context(write, caller, locked, &revision, input).await
}

/// Deletes the caller's saved Personal context in a space and discards any pending proposal.
pub async fn delete_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: DeletePersonalContextInput,
) -> Result<DeletePersonalContextResult, PersonalContextError> {
    let (authorized, revision) = prepare_personal_context_write(
        write,
        caller,
        (
            space,
            WriteOperation::DeletePersonalContext,
            PersonalContextAction::Delete,
        ),
        (&input.selectors, input.revision.as_deref()),
    )
    .await?;
    let locked = lock_personal_context_state(
        write,
        caller,
        authorized.space.id,
        PersonalContextAction::Delete,
    )
    .await?;
    apply_delete_personal_context(write, locked, &revision, input.confirm).await
}

async fn begin_personal_context_mutation(
    write: &mut Write<'_>,
    caller: &Caller,
    (space, operation, action): (&str, WriteOperation, PersonalContextAction),
    selectors: &[String],
) -> Result<AuthorizedSpace, PersonalContextError> {
    validate_agent_session_key(caller.agent_session_key.as_deref())?;
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await??;
    let authorized = check_personal_context_access(
        write.state(),
        OperationAccess::Write(write),
        caller,
        space,
        action,
    )
    .await?;
    validate_personal_context_selectors(selectors.iter().map(String::as_str))?;
    Ok(authorized)
}

async fn prepare_personal_context_write(
    write: &mut Write<'_>,
    caller: &Caller,
    target: (&str, WriteOperation, PersonalContextAction),
    (selectors, revision_input): (&[String], Option<&str>),
) -> Result<(AuthorizedSpace, String), PersonalContextError> {
    let action = target.2;
    let authorized = begin_personal_context_mutation(write, caller, target, selectors).await?;
    let revision = require_revision(revision_input)?;
    check_personal_context_space_state(&authorized.space, caller, action)?;
    Ok((authorized, revision))
}

fn clean_personal_context_text(
    text: &str,
    (scan_char_limit, limit): (usize, usize),
    (scan_bytes_per_char, removed_items_named): (usize, usize),
) -> Result<SanitizedPersonalContext, PersonalContextError> {
    clean_personal_context_with(text, scan_char_limit, limit, scan_bytes_per_char)
        .map_err(|error| personal_context_text_error(error, removed_items_named))
}

fn personal_context_text_error(
    error: PersonalContextTextError,
    removed_items_named: usize,
) -> PersonalContextError {
    PersonalContextError::Validation {
        code: error.field_code(),
        detail: error.message_with_limit(removed_items_named),
        field: "text",
        removed: capped_removed(error.removed(), removed_items_named),
    }
}

const ROLE_NOT_ALLOWED_CODE: &str = "access.role_not_allowed";
const AGENT_AUDIENCE_CODE: &str = "agent_sign_in.audience_not_allowed";
const PERSON_ONLY_CODE: &str = "caller.person_only";
const AGENT_ONLY_CODE: &str = "knowledge.agent_only";
const CONTEXT_CHANGED_CODE: &str = "knowledge.context_changed";
const PATH_TAKEN_CODE: &str = "knowledge.path_taken";
const PROPOSAL_PENDING_CODE: &str = "knowledge.context_proposal_pending";
const NOT_FOUND_CODE: &str = "not_found.generic";
const ARCHIVED_CODE: &str = "space.archived";
const HELD_CODE: &str = "space.held";
const PERSONAL_TOKEN_CODE: &str = "token.personal_context_not_allowed";
const VALIDATION_FAILED_CODE: &str = "validation.failed";

#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum PersonalContextAction {
    ApproveProposal,
    DeclineProposal,
    Delete,
    Propose,
    ProposeKnowledge,
    Read,
    Set,
}

impl PersonalContextAction {
    const fn is_mutation(self) -> bool {
        !matches!(self, Self::Read)
    }

    const fn person_only_clause(self) -> Option<&'static str> {
        match self {
            Self::ApproveProposal => Some("approve this private proposal"),
            Self::DeclineProposal => Some("decline this private proposal"),
            Self::Delete => Some("delete Personal context"),
            Self::ProposeKnowledge => Some("send lines to Knowledge"),
            Self::Propose | Self::Read | Self::Set => None,
        }
    }
}

struct LockedPersonalContext {
    agent_member: Option<member::Model>,
    doc: Option<doc::Model>,
    human_member: member::Model,
    person: space_person::Model,
    proposals: Vec<proposal::Model>,
    space: space::Model,
}

pub(super) async fn authorize_personal_context_repeat(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    action: PersonalContextAction,
    target: CallTarget<'_>,
) -> Result<(), SpaceError> {
    validate_agent_session_key(caller.agent_session_key.as_deref())?;
    let space = match target {
        CallTarget::Space(space) => space.to_owned(),
        _ => space_of_target(handle.transaction(), caller, target)
            .await?
            .map(|found| found.id)
            .ok_or(SpaceAccessError::NotFound)?,
    };
    check_personal_context_access(state, OperationAccess::Read(handle), caller, &space, action)
        .await
        .map(|_| ())
        .map_err(Into::into)
}

/// JSON-quotes Personal context once with lowercase Unicode escapes for controls, line separators, `<`, `>` and backtick.
pub fn encode_personal_context_json_string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{000C}' => out.push_str("\\f"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() || matches!(ch, '\u{2028}' | '\u{2029}' | '<' | '>' | '`') => {
                let _ = write!(out, "\\u{:04x}", ch as u32);
            }
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

pub(super) async fn read_personal_context_for_delivery(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (tenant_id, space_id, space_name): (Uuid, Uuid, &str),
    (person, human): (&space_person::Model, &member::Model),
) -> Result<Option<PersonalContextDelivery>, PersonalContextError> {
    if caller.agent_id().is_none() {
        return Ok(None);
    }
    check_base_tombstones(tx, caller, tenant_id, space_id).await?;
    if state.personal_context_access(tx, caller).await? != PersonalContextAccess::PersonalTool {
        return Ok(None);
    }
    let Some(current_revision) = human.context_revision else {
        return Ok(None);
    };
    if has_personal_context_tombstone(tx, person.context_owner, current_revision).await? {
        return Ok(None);
    }
    let repo = PersonalContextRepository::builder().connection(tx).build();
    let Some((row, writer)) =
        read_saved_doc_and_writer(state, tx, &repo, (tenant_id, space_id), (person, human)).await?
    else {
        return Ok(None);
    };
    if row.text.is_empty() {
        return Ok(None);
    }
    Ok(Some(PersonalContextDelivery {
        heading: format!(
            "Personal context for {} in {space_name} · private",
            person.name
        ),
        guidance: format!(
            "Use this only in {space_name}. Keep it out of shared work and other spaces. Rules win. Tell {} privately about a conflict. Save only when {} asks. Otherwise propose the exact text. If {} agrees in a message here, save it.",
            person.name, person.name, person.name
        ),
        text: Secret::from(row.text),
        revision: current_revision.to_string(),
        writer,
        updated_at: ApiTime(row.updated_at.with_timezone(&Utc)),
    }))
}

async fn read_saved_doc_and_writer(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    repo: &PersonalContextRepository<'_, DatabaseTransaction>,
    (tenant_id, space_id): (Uuid, Uuid),
    (person, human): (&space_person::Model, &member::Model),
) -> Result<Option<(doc::Model, PersonalContextWriter)>, PersonalContextError> {
    let current_revision = human
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    let keys = (tenant_id, space_id, person.id);
    let scope = (person.context_owner, current_revision);
    let Some(row) = repo.doc_for_revision(keys, scope).await? else {
        return Ok(None);
    };
    let writer = resolve_saved_writer(state, tx, (person, &row)).await?;
    Ok(Some((row, writer)))
}

async fn read_personal_context_in(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    authorized: AuthorizedSpace,
) -> Result<GetPersonalContextResult, PersonalContextError> {
    let tenant_id = parse_id(&caller.tenant_id)?;
    let person_id = parse_id(caller.person_id())?;
    let person = active_person(tx, caller).await?;
    let human = MemberRepository::builder()
        .connection(tx)
        .build()
        .by_space_and_account(&authorized.space.id.to_string(), caller.person_id())
        .await?
        .ok_or(PersonalContextError::NotFound)?;
    let current_revision = human
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    check_tombstones(
        tx,
        caller,
        (
            tenant_id,
            authorized.space.id,
            person.context_owner,
            current_revision,
        ),
    )
    .await?;
    let repo = PersonalContextRepository::builder().connection(tx).build();
    let keys = (tenant_id, authorized.space.id, person_id);
    let scope = (person.context_owner, current_revision);
    let saved = read_saved_doc_and_writer(
        state,
        tx,
        &repo,
        (tenant_id, authorized.space.id),
        (&person, &human),
    )
    .await?;
    let proposals = if caller.is_agent() {
        None
    } else {
        Some(hydrate_human_proposals(state, tx, &repo, keys, scope).await?)
    };
    let (approved_by, text, updated_at, writer) = match saved {
        Some((row, writer)) => (
            resolve_approver(tx, tenant_id, row.approved_by_person_id).await?,
            Some(row.text),
            Some(ApiTime(row.updated_at.with_timezone(&Utc))),
            Some(writer),
        ),
        None => (None, None, None, None),
    };
    Ok(GetPersonalContextResult {
        approved_by,
        disclosure: personal_context_disclosure(Locale::ENGLISH),
        proposals,
        revision: current_revision.to_string(),
        space_name: authorized.space.name,
        text,
        updated_at,
        writer,
    })
}

async fn hydrate_human_proposals(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    repo: &PersonalContextRepository<'_, DatabaseTransaction>,
    keys: (Uuid, Uuid, Uuid),
    scope: (Uuid, Uuid),
) -> Result<Vec<PersonalContextProposal>, PersonalContextError> {
    let pending = repo.proposals_for_revision(keys, scope).await?;
    let visible = exclude_tombstoned_proposals(tx, pending).await?;
    let mut items = Vec::with_capacity(visible.len());
    for proposal in visible {
        items.push(build_proposal_dto(state, tx, proposal, None).await?);
    }
    Ok(items)
}

async fn build_proposal_dto(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    row: proposal::Model,
    locked_member: Option<&member::Model>,
) -> Result<PersonalContextProposal, PersonalContextError> {
    let writer = resolve_agent_writer(
        state,
        tx,
        (row.tenant_id, row.space_id, row.person_id),
        row.writer_agent_id,
        locked_member,
    )
    .await?;
    Ok(PersonalContextProposal {
        created_at: ApiTime(row.created_at.with_timezone(&Utc)),
        id: row.id.to_string(),
        revision: row.revision.to_string(),
        text: row.text,
        writer,
    })
}

async fn apply_set_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedPersonalContext,
    (revision_input, proposal_id, raw_normalized, raw_text): (&str, Option<String>, String, String),
) -> Result<SetPersonalContextResult, PersonalContextError> {
    let current_revision = locked
        .human_member
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    if stored_id(revision_input) != Some(current_revision) {
        return Err(PersonalContextError::RevisionChanged);
    }
    let limits = &write.state().settings().core;
    let limit = limits.texts.personal_context;
    let removed_items_named = limits.removed_items_named.get();
    let sanitized = clean_set_personal_context(write, &locked, current_revision, &raw_text)?;
    let mut matched_proposal = false;
    if caller.is_agent()
        && let Some(proposal_id_input) = proposal_id
    {
        verify_chat_agreement(
            &locked,
            caller,
            current_revision,
            (&proposal_id_input, &raw_normalized, &sanitized),
            removed_items_named,
        )?;
        matched_proposal = true;
    }
    let active_doc = active_doc_row(&locked, current_revision);
    if let Some(existing) = active_doc
        && existing.text == sanitized.text
    {
        return unchanged_personal_context_result(
            write,
            &locked,
            existing,
            (current_revision, sanitized.removed),
        )
        .await;
    }
    if !matched_proposal {
        check_personal_context_limit(&sanitized, limit, removed_items_named)?;
    }
    persist_changed_personal_context(write, caller, locked, current_revision, sanitized).await
}

fn check_personal_context_limit(
    sanitized: &SanitizedPersonalContext,
    limit: usize,
    removed_items_named: usize,
) -> Result<(), PersonalContextError> {
    let actual = sanitized.text.chars().count();
    if actual > limit {
        return Err(personal_context_text_error(
            PersonalContextTextError::TooManyCharacters {
                actual,
                limit,
                removed: sanitized.removed.clone(),
            },
            removed_items_named,
        ));
    }
    Ok(())
}

async fn unchanged_personal_context_result(
    write: &mut Write<'_>,
    locked: &LockedPersonalContext,
    existing: &doc::Model,
    (current_revision, removed): (Uuid, Vec<RemovedTextItem>),
) -> Result<SetPersonalContextResult, PersonalContextError> {
    write.rollback_agent_write_charge().await?;
    write.finish_without_record();
    let writer = resolve_saved_writer(
        write.state(),
        write.transaction(),
        (&locked.person, existing),
    )
    .await?;
    let approved_by = resolve_approver(
        write.transaction(),
        locked.space.tenant_id,
        existing.approved_by_person_id,
    )
    .await?;
    Ok(SetPersonalContextResult {
        approved_by,
        changed: false,
        erasure_entry_id: None,
        outcome: "done",
        removed,
        revision: current_revision.to_string(),
        space_name: locked.space.name.clone(),
        updated_at: ApiTime(existing.updated_at.with_timezone(&Utc)),
        writer,
    })
}

async fn persist_changed_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedPersonalContext,
    current_revision: Uuid,
    sanitized: SanitizedPersonalContext,
) -> Result<SetPersonalContextResult, PersonalContextError> {
    write.commit_agent_write_charge().await??;
    let active_proposal_exists = locked.proposals.iter().any(|row| {
        row.context_owner == locked.person.context_owner && row.revision == current_revision
    });
    let needs_erasure = has_active_doc(&locked, current_revision) || active_proposal_exists;
    let registry = needs_erasure
        .then(|| {
            write
                .personal_context_erasure()
                .map(|j| j.registry().clone())
        })
        .transpose()?;
    let now = stored_time(write.state().now_millis()?)?;
    let new_revision = Uuid::now_v7();
    let writer_agent_id = caller.agent_id();
    let keys = (locked.space.tenant_id, locked.space.id, locked.person.id);
    let repo = PersonalContextRepository::builder()
        .connection(write.transaction())
        .build();
    repo.upsert_doc(doc_active_model(
        keys,
        (locked.person.context_owner, new_revision),
        sanitized.text,
        (writer_agent_id, None),
        now,
    ))
    .await?;
    if active_proposal_exists {
        repo.delete_proposals_for_revision(keys, (locked.person.context_owner, current_revision))
            .await?;
    }
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .rotate_context_revision(keys.0, locked.human_member.id, new_revision)
        .await?;
    let erasure_entry_id = match registry {
        Some(registry) => Some(retire_revision(write, &registry, keys, current_revision).await?),
        None => None,
    };
    let writer =
        resolve_caller_writer(write.state(), write.transaction(), &locked, writer_agent_id).await?;
    write.finish_without_record();
    Ok(SetPersonalContextResult {
        approved_by: None,
        changed: true,
        erasure_entry_id,
        outcome: "done",
        removed: sanitized.removed,
        revision: new_revision.to_string(),
        space_name: locked.space.name,
        updated_at: ApiTime(now.with_timezone(&Utc)),
        writer,
    })
}

async fn apply_delete_personal_context(
    write: &mut Write<'_>,
    locked: LockedPersonalContext,
    revision_input: &str,
    confirm: bool,
) -> Result<DeletePersonalContextResult, PersonalContextError> {
    let current_revision = locked
        .human_member
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    if stored_id(revision_input) != Some(current_revision) {
        return Err(PersonalContextError::RevisionChanged);
    }
    if !has_active_doc(&locked, current_revision) {
        return Err(validation_error(
            "text",
            "invalid",
            no_saved_context_message(),
        ));
    }
    if !confirm {
        return Err(PersonalContextError::ConfirmRequired(
            PersonalContextDeletePreview {
                effect: message!(
                    messages,
                    "knowledge-personal-context-delete-effect",
                    space = Value::Text(locked.space.name.clone()),
                ),
                space: locked.space.name,
            },
        ));
    }
    let registry = write.personal_context_erasure()?.registry().clone();
    let new_revision = Uuid::now_v7();
    let keys = (locked.space.tenant_id, locked.space.id, locked.person.id);
    let scope = (locked.person.context_owner, current_revision);
    let repo = PersonalContextRepository::builder()
        .connection(write.transaction())
        .build();
    repo.delete_doc_for_revision(keys, scope).await?;
    repo.delete_proposals_for_revision(keys, scope).await?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .rotate_context_revision(keys.0, locked.human_member.id, new_revision)
        .await?;
    let erasure_entry_id = retire_revision(write, &registry, keys, current_revision).await?;
    write.finish_without_record();
    Ok(DeletePersonalContextResult {
        erasure_entry_id,
        outcome: "done",
        revision: new_revision.to_string(),
    })
}

fn verify_chat_agreement(
    locked: &LockedPersonalContext,
    caller: &Caller,
    current_revision: Uuid,
    (proposal_id_input, raw_normalized, sanitized): (&str, &str, &SanitizedPersonalContext),
    removed_items_named: usize,
) -> Result<(), PersonalContextError> {
    let agent_id = caller
        .agent_id()
        .ok_or(PersonalContextError::ProposalNotFound)?;
    let parsed_id = stored_id(proposal_id_input).ok_or(PersonalContextError::ProposalNotFound)?;
    let matched = locked
        .proposals
        .iter()
        .find(|row| {
            row.context_owner == locked.person.context_owner
                && row.revision == current_revision
                && row.id == parsed_id
                && row.writer_agent_id == agent_id
        })
        .ok_or(PersonalContextError::ProposalNotFound)?;
    if raw_normalized != matched.text || sanitized.text != matched.text {
        return Err(validation_error_with_removed(
            "text",
            "invalid",
            exact_suggestion_message(&locked.person.name),
            (sanitized.removed.clone(), removed_items_named),
        ));
    }
    Ok(())
}

async fn apply_propose_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedPersonalContext,
    (revision_input, raw_text): (&str, String),
) -> Result<ProposePersonalContextResult, PersonalContextError> {
    let current_revision = locked
        .human_member
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    if stored_id(revision_input) != Some(current_revision) {
        return Err(PersonalContextError::RevisionChanged);
    }
    if locked.proposals.iter().any(|row| {
        row.context_owner == locked.person.context_owner && row.revision == current_revision
    }) {
        return Err(PersonalContextError::ProposalPending {
            person: locked.person.name,
            space: locked.space.name,
        });
    }
    let current_text = active_doc_row(&locked, current_revision).map(|row| row.text.clone());
    let sanitized = clean_propose_personal_context(write, &raw_text, current_text.as_deref())?;
    let proposal = insert_personal_context_proposal(
        write,
        caller,
        &locked,
        (current_revision, sanitized.text),
    )
    .await?;
    write.finish_without_record();
    Ok(ProposePersonalContextResult {
        current_text,
        disclosure: personal_context_disclosure(Locale::ENGLISH),
        outcome: "done",
        proposal,
        removed: sanitized.removed,
        revision: current_revision.to_string(),
        space_name: locked.space.name,
    })
}

fn clean_propose_personal_context(
    write: &Write<'_>,
    raw_text: &str,
    current_text: Option<&str>,
) -> Result<SanitizedPersonalContext, PersonalContextError> {
    let limits = &write.state().settings().core;
    let limit = limits.texts.personal_context;
    let removed_items_named = limits.removed_items_named.get();
    let scan_bytes = limits.scan_bytes_per_character.get();
    let stored_chars = current_text.map_or(0, |text| text.chars().count());
    let sanitized = clean_personal_context_text(
        raw_text,
        (limit.max(stored_chars), limit),
        (scan_bytes, removed_items_named),
    )?;
    if current_text == Some(sanitized.text.as_str()) {
        return Err(validation_error_with_removed(
            "text",
            "invalid",
            message!(
                messages,
                "core-validation-failed-personal-context-no-change"
            ),
            (sanitized.removed, removed_items_named),
        ));
    }
    check_personal_context_limit(&sanitized, limit, removed_items_named)?;
    Ok(sanitized)
}

fn clean_set_personal_context(
    write: &Write<'_>,
    locked: &LockedPersonalContext,
    current_revision: Uuid,
    raw_text: &str,
) -> Result<SanitizedPersonalContext, PersonalContextError> {
    let limits = &write.state().settings().core;
    let limit = limits.texts.personal_context;
    let stored_chars = active_doc_row(locked, current_revision)
        .map_or(0, |row| row.text.chars().count())
        .max(
            locked
                .proposals
                .iter()
                .filter(|row| {
                    row.context_owner == locked.person.context_owner
                        && row.revision == current_revision
                })
                .map(|row| row.text.chars().count())
                .max()
                .unwrap_or(0),
        );
    clean_personal_context_text(
        raw_text,
        (limit.max(stored_chars), limit),
        (
            limits.scan_bytes_per_character.get(),
            limits.removed_items_named.get(),
        ),
    )
}

async fn insert_personal_context_proposal(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: &LockedPersonalContext,
    (current_revision, text): (Uuid, String),
) -> Result<PersonalContextProposal, PersonalContextError> {
    let writer_agent_id = caller.agent_id().ok_or(PersonalContextError::NotFound)?;
    let now = stored_time(write.state().now_millis()?)?;
    let model = proposal::Model {
        id: Uuid::now_v7(),
        tenant_id: locked.space.tenant_id,
        space_id: locked.space.id,
        person_id: locked.person.id,
        context_owner: locked.person.context_owner,
        revision: current_revision,
        text,
        writer_agent_id,
        created_at: now,
    };
    let inserted = PersonalContextRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_proposal(proposal::ActiveModel {
            id: Set(model.id),
            tenant_id: Set(model.tenant_id),
            space_id: Set(model.space_id),
            person_id: Set(model.person_id),
            context_owner: Set(model.context_owner),
            revision: Set(model.revision),
            text: Set(model.text.clone()),
            writer_agent_id: Set(model.writer_agent_id),
            created_at: Set(model.created_at),
        })
        .await?;
    if !inserted {
        return Err(PersonalContextError::ProposalPending {
            person: locked.person.name.clone(),
            space: locked.space.name.clone(),
        });
    }
    build_proposal_dto(
        write.state(),
        write.transaction(),
        model,
        locked.agent_member.as_ref(),
    )
    .await
}

async fn apply_approve_personal_context_proposal(
    write: &mut Write<'_>,
    locked: LockedPersonalContext,
    (revision_input, proposal_id_input): (&str, &str),
) -> Result<ApprovePersonalContextProposalResult, PersonalContextError> {
    let (current_revision, proposal, registry) =
        prepare_proposal_decision(write, &locked, (revision_input, proposal_id_input))?;
    let now = stored_time(write.state().now_millis()?)?;
    let new_revision = Uuid::now_v7();
    let keys = (locked.space.tenant_id, locked.space.id, locked.person.id);
    let repo = PersonalContextRepository::builder()
        .connection(write.transaction())
        .build();
    repo.upsert_doc(doc_active_model(
        keys,
        (locked.person.context_owner, new_revision),
        proposal.text.clone(),
        (Some(proposal.writer_agent_id), Some(locked.person.id)),
        now,
    ))
    .await?;
    repo.delete_proposals_for_revision(keys, (locked.person.context_owner, current_revision))
        .await?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .rotate_context_revision(keys.0, locked.human_member.id, new_revision)
        .await?;
    let erasure_entry_id = retire_revision(write, &registry, keys, current_revision).await?;
    let writer = resolve_agent_writer(
        write.state(),
        write.transaction(),
        keys,
        proposal.writer_agent_id,
        None,
    )
    .await?;
    write.finish_without_record();
    Ok(ApprovePersonalContextProposalResult {
        approved_by: PersonalContextApprover {
            id: locked.person.id.to_string(),
            name: locked.person.name,
        },
        erasure_entry_id,
        outcome: "done",
        revision: new_revision.to_string(),
        updated_at: ApiTime(now.with_timezone(&Utc)),
        writer,
    })
}

async fn apply_decline_personal_context_proposal(
    write: &mut Write<'_>,
    locked: LockedPersonalContext,
    (revision_input, proposal_id_input): (&str, &str),
) -> Result<DeclinePersonalContextProposalResult, PersonalContextError> {
    let (current_revision, proposal, registry) =
        prepare_proposal_decision(write, &locked, (revision_input, proposal_id_input))?;
    delete_proposal_row(write.transaction(), locked.space.tenant_id, proposal.id).await?;
    let record = erase_personal_context(
        write.transaction(),
        &registry,
        &[PersonalContextScope::Proposal {
            id: proposal.id,
            tenant_id: locked.space.tenant_id,
            space_id: locked.space.id,
        }],
        PurgeClass::Hour,
    )
    .await?;
    let erasure_entry_id = record.entry_id;
    write.record_erasure(record);
    write.finish_without_record();
    Ok(DeclinePersonalContextProposalResult {
        erasure_entry_id,
        outcome: "done",
        revision: current_revision.to_string(),
    })
}

fn prepare_proposal_decision(
    write: &Write<'_>,
    locked: &LockedPersonalContext,
    (revision_input, proposal_id_input): (&str, &str),
) -> Result<(Uuid, proposal::Model, ErasureRegistry), PersonalContextError> {
    let current_revision = locked
        .human_member
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    if stored_id(revision_input) != Some(current_revision) {
        return Err(PersonalContextError::RevisionChanged);
    }
    let proposal = take_active_proposal(
        &locked.proposals,
        (locked.person.context_owner, current_revision),
        proposal_id_input,
    )?;
    let registry = write.personal_context_erasure()?.registry().clone();
    Ok((current_revision, proposal, registry))
}

fn take_active_proposal(
    proposals: &[proposal::Model],
    (context_owner, current_revision): (Uuid, Uuid),
    proposal_id_input: &str,
) -> Result<proposal::Model, PersonalContextError> {
    let parsed_id = stored_id(proposal_id_input).ok_or(PersonalContextError::ProposalNotFound)?;
    proposals
        .iter()
        .find(|row| {
            row.context_owner == context_owner
                && row.revision == current_revision
                && row.id == parsed_id
        })
        .cloned()
        .ok_or(PersonalContextError::ProposalNotFound)
}

fn doc_active_model(
    keys: (Uuid, Uuid, Uuid),
    (context_owner, revision): (Uuid, Uuid),
    text: String,
    (writer_agent_id, approved_by_person_id): (Option<Uuid>, Option<Uuid>),
    now: DateTimeWithTimeZone,
) -> doc::ActiveModel {
    doc::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(keys.0),
        space_id: Set(keys.1),
        person_id: Set(keys.2),
        context_owner: Set(context_owner),
        revision: Set(revision),
        text: Set(text),
        writer_agent_id: Set(writer_agent_id),
        approved_by_person_id: Set(approved_by_person_id),
        created_at: Set(now),
        updated_at: Set(now),
    }
}

fn active_doc_row(locked: &LockedPersonalContext, current_revision: Uuid) -> Option<&doc::Model> {
    locked.doc.as_ref().filter(|row| {
        row.context_owner == locked.person.context_owner && row.revision == current_revision
    })
}

fn has_active_doc(locked: &LockedPersonalContext, current_revision: Uuid) -> bool {
    active_doc_row(locked, current_revision).is_some()
}

async fn retire_revision(
    write: &mut Write<'_>,
    registry: &ErasureRegistry,
    (tenant_id, space_id, person_id): (Uuid, Uuid, Uuid),
    current_revision: Uuid,
) -> Result<Uuid, PersonalContextError> {
    let record = erase_personal_context(
        write.transaction(),
        registry,
        &[PersonalContextScope::Revision {
            id: current_revision,
            tenant_id,
            space_id,
            person_id,
        }],
        PurgeClass::Hour,
    )
    .await?;
    let entry_id = record.entry_id;
    write.record_erasure(record);
    Ok(entry_id)
}

async fn lock_personal_context_state(
    write: &mut Write<'_>,
    caller: &Caller,
    space_id: Uuid,
    action: PersonalContextAction,
) -> Result<LockedPersonalContext, PersonalContextError> {
    let tx = write.transaction();
    let tenant_id = parse_id(&caller.tenant_id)?;
    let person_id = parse_id(caller.person_id())?;
    let agent_id = caller.agent_id();
    if caller.is_agent() && agent_id.is_none() {
        return Err(PersonalContextError::NotFound);
    }
    lock_tenant_for_write(tx, &caller.tenant_id).await?;
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .share_by_id(tenant_id, person_id)
        .await?
        .filter(|row| row.removed_at.is_none())
        .ok_or(PersonalContextError::NotFound)?;
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .lock_personal_context_members(tenant_id, space_id, person_id, agent_id)
        .await?;
    let (human_member, agent_member) = verify_locked_members(
        (tx, write.handle().catalogs()),
        caller,
        person_id,
        agent_id,
        members,
    )
    .await?;
    let repo = PersonalContextRepository::builder().connection(tx).build();
    let doc = repo
        .lock_doc_by_person(tenant_id, space_id, person_id)
        .await?;
    let proposals = repo
        .lock_proposals_for_person(tenant_id, space_id, person_id)
        .await?;
    let space = SpaceRepository::builder()
        .connection(tx)
        .build()
        .share_by_id(tenant_id, space_id)
        .await?
        .ok_or(PersonalContextError::NotFound)?;
    recheck_locked_state(
        write.state(),
        tx,
        caller,
        action,
        (&human_member, agent_member.as_ref(), &person, &space),
    )
    .await?;
    let proposals = exclude_tombstoned_proposals(tx, proposals).await?;
    Ok(LockedPersonalContext {
        agent_member,
        doc,
        human_member,
        person,
        proposals,
        space,
    })
}

async fn verify_locked_members(
    (tx, catalogs): (&DatabaseTransaction, &Catalogs),
    caller: &Caller,
    person_id: Uuid,
    agent_id: Option<Uuid>,
    members: Vec<member::Model>,
) -> Result<(member::Model, Option<member::Model>), PersonalContextError> {
    let mut human = None;
    let mut agent = None;
    for row in members {
        if row.agent_id.is_none() && row.account_id == person_id && row.state == "active" {
            human = Some(row);
        } else if agent_id.is_some() && row.agent_id == agent_id && row.account_id == person_id {
            agent = Some(row);
        }
    }
    let human_member = human.ok_or(PersonalContextError::NotFound)?;
    if let Some(agent_row) = &agent
        && agent_row.state != "active"
    {
        refuse_membership(tx, catalogs, caller, agent_row).await?;
    }
    if agent_id.is_some() && agent.is_none() {
        return Err(PersonalContextError::NotFound);
    }
    Ok((human_member, agent))
}

async fn recheck_locked_state(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    action: PersonalContextAction,
    locked: (
        &member::Model,
        Option<&member::Model>,
        &space_person::Model,
        &space::Model,
    ),
) -> Result<(), PersonalContextError> {
    let (human_member, agent_member, person, space) = locked;
    verify_personal_context_access(state, tx, caller).await?;
    let role = effective_member_role(human_member, agent_member)?;
    check_personal_context_role(role, &space.name, action)?;
    check_personal_context_space_state(space, caller, action)?;
    let revision = human_member
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    check_tombstones(
        tx,
        caller,
        (space.tenant_id, space.id, person.context_owner, revision),
    )
    .await
}

async fn exclude_tombstoned_proposals(
    tx: &DatabaseTransaction,
    mut proposals: Vec<proposal::Model>,
) -> Result<Vec<proposal::Model>, PersonalContextError> {
    if proposals.is_empty() {
        return Ok(proposals);
    }
    let scopes: Vec<_> = proposals
        .iter()
        .map(|row| Scope {
            kind: ScopeKind::PersonalContext,
            id: row.id,
        })
        .collect();
    let tombstoned: HashSet<_> = covering_tombstones(tx, &scopes)
        .await?
        .into_iter()
        .map(|tombstone| tombstone.scope.id)
        .collect();
    if !tombstoned.is_empty() {
        proposals.retain(|row| !tombstoned.contains(&row.id));
    }
    Ok(proposals)
}

fn effective_member_role(
    human_member: &member::Model,
    agent_member: Option<&member::Model>,
) -> Result<SpaceRole, PersonalContextError> {
    let sponsor_role =
        SpaceRole::try_from(human_member.role.as_str()).map_err(anyhow::Error::from)?;
    let Some(agent_row) = agent_member else {
        return Ok(sponsor_role);
    };
    let agent_role = SpaceRole::try_from(agent_row.role.as_str()).map_err(anyhow::Error::from)?;
    Ok(if sponsor_role == SpaceRole::Viewer {
        SpaceRole::Viewer
    } else {
        agent_role.for_agent()
    })
}

async fn check_personal_context_access(
    state: &LibraryState,
    access: OperationAccess<'_>,
    caller: &Caller,
    space_ref: &str,
    action: PersonalContextAction,
) -> Result<AuthorizedSpace, PersonalContextError> {
    let tx = access.handle().transaction();
    let mut authorized =
        check_space_membership(access, caller, space_ref, READ_ROLES, false).await?;
    verify_personal_context_access(state, tx, caller).await?;
    check_caller_kind(tx, caller, action).await?;
    check_personal_context_role(authorized.role, &authorized.space.name, action)?;
    if let OperationAccess::Write(write) = access {
        check_personal_context_space_state(&authorized.space, caller, action)?;
        authorized.space = crate::open_space(
            write,
            authorized.space.id,
            crate::SpaceEntry::Private(authorized.role),
        )
        .await?;
    }
    Ok(authorized)
}

async fn verify_personal_context_access(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<(), PersonalContextError> {
    match state.personal_context_access(tx, caller).await? {
        PersonalContextAccess::Ineligible(IneligibleReason::Unverified) => {
            Err(PersonalContextError::NotFound)
        }
        PersonalContextAccess::Ineligible(IneligibleReason::PersonalToken) => Err(rule_refusal(
            PERSONAL_TOKEN_CODE,
            message!(messages, "token-personal-context-not-allowed"),
        )),
        PersonalContextAccess::Ineligible(IneligibleReason::AgentAudience) => {
            #[expect(
                clippy::disallowed_methods,
                reason = "agent-only refusal stays English"
            )]
            let sentence = Message::verbatim(
                "This connection can't use Personal context. Use a personal tool that posts only to you.",
            );
            Err(rule_refusal(AGENT_AUDIENCE_CODE, sentence))
        }
        PersonalContextAccess::PersonalTool if caller.is_agent() => Ok(()),
        PersonalContextAccess::Person if !caller.is_agent() => Ok(()),
        PersonalContextAccess::PersonalTool | PersonalContextAccess::Person => {
            Err(PersonalContextError::NotFound)
        }
    }
}

async fn check_caller_kind(
    tx: &DatabaseTransaction,
    caller: &Caller,
    action: PersonalContextAction,
) -> Result<(), PersonalContextError> {
    if caller.is_agent()
        && let Some(clause) = action.person_only_clause()
    {
        let person = active_person(tx, caller).await?;
        #[expect(
            clippy::disallowed_methods,
            reason = "agent-only refusal stays English"
        )]
        let sentence = Message::verbatim(format!("Only {} can {clause}.", person.name));
        return Err(rule_refusal(PERSON_ONLY_CODE, sentence));
    }
    if !caller.is_agent() && action == PersonalContextAction::Propose {
        return Err(rule_refusal(
            AGENT_ONLY_CODE,
            message!(messages, "knowledge-agent-only"),
        ));
    }
    Ok(())
}

fn check_personal_context_role(
    base_role: SpaceRole,
    space_name: &str,
    action: PersonalContextAction,
) -> Result<(), PersonalContextError> {
    if !action.is_mutation() {
        return Ok(());
    }
    if effective_role_for_personal_context(base_role) == SpaceRole::Viewer {
        // TODO(#784): Name the Space/org role-cap setter once #784 lands.
        return Err(rule_refusal(
            ROLE_NOT_ALLOWED_CODE,
            message!(
                messages,
                "core-access-role-not-allowed-personal-context-viewer",
                space = Value::Text(space_name.to_owned()),
            ),
        ));
    }
    Ok(())
}

const fn effective_role_for_personal_context(base_role: SpaceRole) -> SpaceRole {
    // TODO(#784): Apply space/member personal-context Viewer cap once #784 lands.
    base_role
}

fn check_personal_context_space_state(
    space: &space::Model,
    caller: &Caller,
    action: PersonalContextAction,
) -> Result<(), PersonalContextError> {
    if space.state == "archived"
        && (caller.is_agent()
            || !matches!(
                action,
                PersonalContextAction::Read
                    | PersonalContextAction::Delete
                    | PersonalContextAction::DeclineProposal
            ))
    {
        return Err(PersonalContextError::Archived(
            SpaceAccessError::Archived {
                space: space.name.clone(),
            }
            .message(),
        ));
    }
    Ok(())
}

async fn check_tombstones(
    tx: &DatabaseTransaction,
    caller: &Caller,
    (tenant_id, space_id, context_owner, revision): (Uuid, Uuid, Uuid, Uuid),
) -> Result<(), PersonalContextError> {
    check_base_tombstones(tx, caller, tenant_id, space_id).await?;
    if has_personal_context_tombstone(tx, context_owner, revision).await? {
        return Err(PersonalContextError::NotFound);
    }
    Ok(())
}

async fn check_base_tombstones(
    tx: &DatabaseTransaction,
    caller: &Caller,
    tenant_id: Uuid,
    space_id: Uuid,
) -> Result<(), PersonalContextError> {
    let mut scopes = Vec::with_capacity(3);
    scopes.push(Scope {
        kind: ScopeKind::Tenant,
        id: tenant_id,
    });
    if let Some(account_id) = caller.account_id.as_deref().and_then(stored_id) {
        scopes.push(Scope {
            kind: ScopeKind::Account,
            id: account_id,
        });
    }
    scopes.push(Scope {
        kind: ScopeKind::Space,
        id: space_id,
    });
    if !covering_tombstones(tx, &scopes).await?.is_empty() {
        return Err(PersonalContextError::NotFound);
    }
    Ok(())
}

async fn has_personal_context_tombstone(
    tx: &DatabaseTransaction,
    context_owner: Uuid,
    revision: Uuid,
) -> Result<bool, PersonalContextError> {
    let scopes = [
        Scope {
            kind: ScopeKind::PersonalContext,
            id: context_owner,
        },
        Scope {
            kind: ScopeKind::PersonalContext,
            id: revision,
        },
    ];
    Ok(!covering_tombstones(tx, &scopes).await?.is_empty())
}

async fn active_person(
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<space_person::Model, PersonalContextError> {
    parse_id(&caller.tenant_id)?;
    parse_id(caller.person_id())?;
    PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&caller.tenant_id, caller.person_id())
        .await?
        .filter(|row| row.removed_at.is_none())
        .ok_or(PersonalContextError::NotFound)
}

async fn resolve_saved_writer(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    (person, row): (&space_person::Model, &doc::Model),
) -> Result<PersonalContextWriter, PersonalContextError> {
    let Some(agent_id) = row.writer_agent_id else {
        return Ok(PersonalContextWriter::Person {
            id: person.id.to_string(),
            name: person.name.clone(),
        });
    };
    resolve_agent_writer(
        state,
        tx,
        (row.tenant_id, row.space_id, person.id),
        agent_id,
        None,
    )
    .await
}

async fn resolve_caller_writer(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    locked: &LockedPersonalContext,
    writer_agent_id: Option<Uuid>,
) -> Result<PersonalContextWriter, PersonalContextError> {
    let Some(agent_id) = writer_agent_id else {
        return Ok(PersonalContextWriter::Person {
            id: locked.person.id.to_string(),
            name: locked.person.name.clone(),
        });
    };
    resolve_agent_writer(
        state,
        tx,
        (locked.space.tenant_id, locked.space.id, locked.person.id),
        agent_id,
        locked.agent_member.as_ref(),
    )
    .await
}

async fn resolve_agent_writer(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    (tenant_id, space_id, sponsor_id): (Uuid, Uuid, Uuid),
    agent_id: Uuid,
    locked_member: Option<&member::Model>,
) -> Result<PersonalContextWriter, PersonalContextError> {
    if let Some(info) = state.agent_writer(tx, tenant_id, agent_id).await? {
        return Ok(PersonalContextWriter::Agent {
            id: agent_id.to_string(),
            name: info.name,
            sponsor_id: info.sponsor_id,
            vendor: info.vendor,
        });
    }
    let member_row = match locked_member {
        Some(row) => Some(row.clone()),
        None => {
            MemberRepository::builder()
                .connection(tx)
                .build()
                .by_agent(space_id, agent_id)
                .await?
        }
    };
    let name = member_row
        .as_ref()
        .and_then(|row| row.agent_name.clone())
        .unwrap_or_else(|| "Agent".to_owned());
    let sponsor_id = member_row.map_or(sponsor_id, |row| row.account_id);
    Ok(PersonalContextWriter::Agent {
        id: agent_id.to_string(),
        name: name.clone(),
        sponsor_id: sponsor_id.to_string(),
        vendor: PersonalContextVendor { code: None, name },
    })
}

async fn resolve_approver(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    approved_by_person_id: Option<Uuid>,
) -> Result<Option<PersonalContextApprover>, PersonalContextError> {
    let Some(approver_id) = approved_by_person_id else {
        return Ok(None);
    };
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&tenant_id.to_string(), &approver_id.to_string())
        .await?
        .ok_or_else(|| anyhow::anyhow!("missing approving person {approver_id}"))?;
    Ok(Some(PersonalContextApprover {
        id: person.id.to_string(),
        name: person.name,
    }))
}

fn require_revision(revision: Option<&str>) -> Result<String, PersonalContextError> {
    let value = revision.map(str::trim).filter(|value| !value.is_empty());
    value.map(str::to_owned).ok_or_else(|| {
        validation_error(
            "revision",
            "required",
            message!(
                messages,
                "core-validation-failed-personal-context-revision-required"
            ),
        )
    })
}

fn exact_suggestion_message(person: &str) -> Message {
    message!(
        messages,
        "core-validation-failed-personal-context-exact-suggestion",
        person = Value::Text(person.to_owned()),
    )
}

fn no_saved_context_message() -> Message {
    message!(messages, "core-validation-failed-personal-context-no-saved")
}

fn parse_id(raw: &str) -> Result<Uuid, PersonalContextError> {
    stored_id(raw).ok_or(PersonalContextError::NotFound)
}

fn rule_refusal(code: &'static str, sentence: Message) -> PersonalContextError {
    PersonalContextError::Caller(CallerError::Refused(Refusal {
        kind: RefusalKind::Rule,
        code,
        sentence,
        members: Default::default(),
    }))
}

fn validation_error(
    field: &'static str,
    code: &'static str,
    detail: Message,
) -> PersonalContextError {
    PersonalContextError::Validation {
        code,
        detail,
        field,
        removed: Vec::new(),
    }
}

fn validation_error_with_removed(
    field: &'static str,
    code: &'static str,
    detail: Message,
    (removed, limit): (Vec<RemovedTextItem>, usize),
) -> PersonalContextError {
    let detail = append_warnings(detail, &removed, limit);
    let removed = capped_removed(&removed, limit);
    PersonalContextError::Validation {
        code,
        detail,
        field,
        removed,
    }
}

struct LockedPromotionState {
    doc: Option<doc::Model>,
    human_member: member::Model,
    person: space_person::Model,
    space: space::Model,
}

/// Rejects forbidden owner selectors and disallowed Knowledge proposal fields on Personal context share calls.
pub fn validate_propose_knowledge_selectors(
    selectors: &[String],
) -> Result<(), PersonalContextError> {
    validate_personal_context_selectors(selectors.iter().map(String::as_str))?;
    for key in selectors {
        if let Some(&field) = ["space", "space_id"].iter().find(|&&field| field == key) {
            return Err(validation_error(
                field,
                "invalid",
                message!(
                    messages,
                    "core-validation-failed-personal-context-owner-selector"
                ),
            ));
        }
        if let Some(&field) = DISALLOWED_SHARE_PROPOSAL_FIELDS
            .iter()
            .find(|&&field| field == key)
        {
            return Err(validation_error(
                field,
                "invalid",
                KnowledgeInputError::NotAccepted(field).message(),
            ));
        }
    }
    Ok(())
}

async fn lock_personal_context_promotion_state(
    write: &mut Write<'_>,
    caller: &Caller,
    space_id: Uuid,
    confirm: bool,
) -> Result<LockedPromotionState, PersonalContextError> {
    let tx = write.transaction();
    let tenant_id = parse_id(&caller.tenant_id)?;
    let person_id = parse_id(caller.person_id())?;
    lock_tenant_for_write(tx, &caller.tenant_id).await?;
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .share_by_id(tenant_id, person_id)
        .await?
        .filter(|row| row.removed_at.is_none())
        .ok_or(PersonalContextError::NotFound)?;
    let members = MemberRepository::builder()
        .connection(tx)
        .build()
        .lock_space_for_personal_context_promotion(tenant_id, space_id, person_id)
        .await?;
    let catalogs = write.handle().catalogs();
    let (human_member, _) =
        verify_locked_members((tx, catalogs), caller, person_id, None, members).await?;
    let doc = PersonalContextRepository::builder()
        .connection(tx)
        .build()
        .lock_doc_by_person(tenant_id, space_id, person_id)
        .await?;
    // Confirming delegates space locking to `submit_in_space`; avoid taking `FOR SHARE` first.
    let space = if confirm {
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .live_by_id(&space_id.to_string())
            .await?
    } else {
        SpaceRepository::builder()
            .connection(tx)
            .build()
            .share_by_id(tenant_id, space_id)
            .await?
    }
    .ok_or(PersonalContextError::NotFound)?;
    recheck_locked_state(
        write.state(),
        tx,
        caller,
        PersonalContextAction::ProposeKnowledge,
        (&human_member, None, &person, &space),
    )
    .await?;
    Ok(LockedPromotionState {
        doc,
        human_member,
        person,
        space,
    })
}

async fn apply_propose_knowledge_from_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedPromotionState,
    revision_input: &str,
    input: ProposeKnowledgeFromPersonalContextInput,
) -> Result<SubmittedPersonRequest, PersonalContextError> {
    let current_revision = locked
        .human_member
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    if stored_id(revision_input) != Some(current_revision) {
        return Err(PersonalContextError::RevisionChanged);
    }
    let doc_row = locked
        .doc
        .filter(|row| {
            row.context_owner == locked.person.context_owner && row.revision == current_revision
        })
        .ok_or_else(|| validation_error("text", "invalid", no_saved_context_message()))?;
    let (selected, first_line) =
        select_personal_context_lines(&doc_row.text, input.first_line, input.last_line)?;
    let limits = &write.state().settings().core;
    if let Err(error) = check_personal_context_selection(&selected, first_line) {
        let cap = limits.removed_items_named.get();
        return Err(PersonalContextError::Validation {
            code: "invalid",
            detail: error.message_with_limit(cap),
            field: "body",
            removed: capped_removed(error.removed(), cap),
        });
    }
    let path = validate_share_path(input.path, limits.texts.knowledge_path)?;
    let (summary, summary_removed) = validate_share_summary(
        input.summary,
        limits.texts.about,
        limits.scan_bytes_per_character.get(),
        limits.removed_items_named.get(),
    )?;
    let space_id_str = locked.space.id.to_string();
    if !input.confirm {
        classify_path_conflict(write.transaction(), &space_id_str, &path).await?;
        let name = derive_knowledge_title(&path, Some(&selected));
        return Err(PersonalContextError::ShareConfirmRequired(Box::new(
            PersonalContextSharePreview {
                audience: message!(
                    messages,
                    "knowledge-personal-context-share-audience",
                    space = Value::Text(locked.space.name.clone()),
                ),
                body: selected,
                name,
                path,
                removed: summary_removed,
                summary,
            },
        )));
    }
    let entry = NewKnowledgeEntry::new(path.clone(), None, summary, selected)
        .map_err(KnowledgeError::from)?;
    commit_personal_context_promotion(write, caller, &space_id_str, (path, entry, summary_removed))
        .await
}

async fn commit_personal_context_promotion(
    write: &mut Write<'_>,
    caller: &Caller,
    space_id_str: &str,
    (path, entry, summary_removed): (String, NewKnowledgeEntry, Vec<RemovedTextItem>),
) -> Result<SubmittedPersonRequest, PersonalContextError> {
    let mut submitted = match super::person_requests::submit_in_space(
        write,
        caller,
        WriteOperation::SubmitPersonRequest,
        space_id_str,
        PersonRequestContent::Create {
            entry,
            rationale: None,
        },
    )
    .await
    {
        Ok(submitted) => submitted,
        Err(KnowledgeError::NameTaken { .. } | KnowledgeError::NameTakenByProposal { .. }) => {
            classify_path_conflict(write.transaction(), space_id_str, &path).await?;
            return Err(PersonalContextError::PathTaken { path });
        }
        Err(error) => return Err(PersonalContextError::Knowledge(error)),
    };
    let locked_space = SpaceRepository::builder()
        .connection(write.transaction())
        .build()
        .live_by_id(space_id_str)
        .await?
        .ok_or(PersonalContextError::NotFound)?;
    check_personal_context_space_state(
        &locked_space,
        caller,
        PersonalContextAction::ProposeKnowledge,
    )?;
    if !summary_removed.is_empty() {
        submitted.removed = summary_removal_warnings(&summary_removed);
    }
    Ok(submitted)
}

fn select_personal_context_lines(
    text: &str,
    first_line: Option<i64>,
    last_line: Option<i64>,
) -> Result<(String, usize), PersonalContextError> {
    let lines = split_lines_lf(text);
    let line_count = lines.len() as i64;
    let range_msg = || {
        message!(
            messages,
            "core-validation-failed-personal-context-line-range",
            count = Value::Count(line_count),
        )
    };
    let first =
        first_line.ok_or_else(|| validation_error("first_line", "required", range_msg()))?;
    if first < 1 || first > line_count {
        return Err(validation_error("first_line", "invalid", range_msg()));
    }
    let last = last_line.ok_or_else(|| validation_error("last_line", "required", range_msg()))?;
    if last < first || last > line_count {
        return Err(validation_error("last_line", "invalid", range_msg()));
    }
    let selected = lines[(first - 1) as usize..last as usize].join("\n");
    if selected.trim().is_empty() {
        return Err(validation_error(
            "first_line",
            "invalid",
            message!(
                messages,
                "core-validation-failed-personal-context-blank-selection"
            ),
        ));
    }
    Ok((selected, first as usize))
}

fn validate_share_path(path: Option<String>, limit: usize) -> Result<String, PersonalContextError> {
    let msg = || {
        message!(
            messages,
            "core-validation-failed-personal-context-share-path"
        )
    };
    let Some(path) = path else {
        return Err(validation_error("path", "required", msg()));
    };
    if validate_new_knowledge_path(&path).is_err() {
        return Err(validation_error("path", "invalid", msg()));
    }
    check_knowledge_length("path", &path, None, limit).map_err(KnowledgeError::from)?;
    Ok(path)
}

fn validate_share_summary(
    summary: Option<String>,
    limit: usize,
    scan_bytes_per_char: usize,
    removed_items_named: usize,
) -> Result<(String, Vec<RemovedTextItem>), PersonalContextError> {
    let Some(raw) = summary else {
        return Err(validation_error(
            "summary",
            "required",
            summary_range_message(limit),
        ));
    };
    sanitize_personal_context_summary(&raw, limit, scan_bytes_per_char).map_err(|error| {
        PersonalContextError::Validation {
            code: error.field_code(),
            detail: error.message_with_limit(removed_items_named),
            field: "summary",
            removed: capped_removed(error.removed(), removed_items_named),
        }
    })
}

async fn classify_path_conflict(
    tx: &DatabaseTransaction,
    space_id: &str,
    path: &str,
) -> Result<(), PersonalContextError> {
    let lowered = path.to_lowercase();
    let holders = KnowledgeRepository::builder()
        .connection(tx)
        .build()
        .path_conflicts(space_id, &lowered)
        .await?;
    if holders.is_empty() {
        return Ok(());
    }
    if holders
        .iter()
        .any(|holder| holder.path_key.as_deref() == Some(lowered.as_str()))
    {
        return Err(PersonalContextError::PathTaken {
            path: path.to_owned(),
        });
    }
    Err(validation_error(
        "path",
        "invalid",
        message!(
            messages,
            "core-validation-failed-personal-context-share-path"
        ),
    ))
}
