use std::collections::HashSet;

use chrono::Utc;
use lorebay_http::ApiTime;
use lorebay_storage::{
    ErasureRegistry, PurgeClass, Scope, ScopeKind, StorageError, covering_tombstones,
};
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::SpaceError;
use super::personal_context_erasure::{PersonalContextScope, erase_personal_context};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, check_space_unlocked,
    refuse_membership,
};
use super::stored::{stored_id, stored_time};
use super::tenants::{TenantError, lock_tenant_for_write};
use super::{CallerError, validate_agent_session_key};
use crate::entity::{
    member, space, space_person, space_personal_context as doc,
    space_personal_context_proposal as proposal,
};
use crate::operation::OperationAccess;
use crate::repository::{
    MemberRepository, PersonRepository, PersonalContextRepository, SpaceRepository,
};
use crate::{
    CallTarget, Caller, IneligibleReason, LibraryState, OperationHandle, PersonalContextAccess,
    PersonalContextVendor, PersonalContextWriter, Refusal, RefusalKind, RemovedTextItem, Write,
    WriteOperation, sanitize_personal_context, space_of_target,
};

pub const PERSONAL_CONTEXT_DISCLOSURE: &str = "Tools that post only to you in this space receive this text automatically, including tools already connected. Review or disconnect them in My agents. Each tool's own data terms apply. Anyone with database access can read the stored text.";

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

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum PersonalContextError {
    #[error(transparent)]
    Access(SpaceAccessError),
    #[error("{0}")]
    Archived(String),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("Review the deletion before continuing.")]
    ConfirmRequired(PersonalContextDeletePreview),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{detail}")]
    Held { detail: String, reason: String },
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("It doesn't exist or you don't have access.")]
    NotFound,
    #[error("This private proposal doesn't exist or you don't have access.")]
    ProposalNotFound,
    #[error(
        "A Personal context proposal is already waiting in {space}. Wait for {person} to decide before suggesting another change."
    )]
    ProposalPending { person: String, space: String },
    #[error("Your Personal context changed. Read it again before continuing.")]
    RevisionChanged,
    #[error("{detail}")]
    Validation {
        code: &'static str,
        detail: String,
        field: &'static str,
        removed: Vec<RemovedTextItem>,
    },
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

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PersonalContextDeletePreview {
    pub effect: String,
    pub space: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct GetPersonalContextResult {
    pub approved_by: Option<PersonalContextApprover>,
    pub disclosure: &'static str,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proposals: Option<Vec<PersonalContextProposal>>,
    pub revision: String,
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

impl PersonalContextError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Archived(_) => ARCHIVED_CODE,
            Self::Caller(error) => error.code(),
            Self::ConfirmRequired(_) | Self::Validation { .. } => VALIDATION_FAILED_CODE,
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Held { .. } => HELD_CODE,
            Self::NotFound | Self::ProposalNotFound => NOT_FOUND_CODE,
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
            PersonalContextError::NotFound | PersonalContextError::ProposalNotFound => {
                Self::Access(SpaceAccessError::NotFound)
            }
            other => Self::Internal(anyhow::Error::new(other)),
        }
    }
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
                "Choose a space. Personal context always belongs to you.".to_owned(),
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
    validate_agent_session_key(caller.agent_session_key.as_deref())?;
    write
        .begin_operation(
            caller,
            WriteOperation::SetPersonalContext,
            CallTarget::Space(space),
        )
        .await??;
    let authorized = check_personal_context_access(
        write.state(),
        OperationAccess::Write(write),
        caller,
        space,
        PersonalContextAction::Set,
    )
    .await?;
    validate_personal_context_selectors(input.selectors.iter().map(String::as_str))?;
    if !caller.is_agent() && input.proposal_id.is_some() {
        let person = active_person(write.transaction(), caller).await?;
        return Err(validation_error(
            "proposal_id",
            "invalid",
            format!("Save the exact suggestion you showed {}.", person.name),
        ));
    }
    let revision = require_revision(input.revision.as_deref())?;
    check_personal_context_space_state(&authorized.space, caller, PersonalContextAction::Set)?;
    let sanitized = sanitize_personal_context(&input.text).map_err(|error| {
        PersonalContextError::Validation {
            code: error.field_code(),
            detail: error.detail(),
            field: "text",
            removed: error.removed().to_vec(),
        }
    })?;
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
        (&revision, input.proposal_id, sanitized),
    )
    .await
}

/// Deletes the caller's saved Personal context in a space and discards any pending proposal.
pub async fn delete_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: DeletePersonalContextInput,
) -> Result<DeletePersonalContextResult, PersonalContextError> {
    validate_agent_session_key(caller.agent_session_key.as_deref())?;
    write
        .begin_operation(
            caller,
            WriteOperation::DeletePersonalContext,
            CallTarget::Space(space),
        )
        .await??;
    let authorized = check_personal_context_access(
        write.state(),
        OperationAccess::Write(write),
        caller,
        space,
        PersonalContextAction::Delete,
    )
    .await?;
    validate_personal_context_selectors(input.selectors.iter().map(String::as_str))?;
    let revision = require_revision(input.revision.as_deref())?;
    check_personal_context_space_state(&authorized.space, caller, PersonalContextAction::Delete)?;
    let locked = lock_personal_context_state(
        write,
        caller,
        authorized.space.id,
        PersonalContextAction::Delete,
    )
    .await?;
    apply_delete_personal_context(write, locked, &revision, input.confirm).await
}

const ROLE_NOT_ALLOWED_CODE: &str = "access.role_not_allowed";
const AGENT_AUDIENCE_CODE: &str = "agent_sign_in.audience_not_allowed";
const PERSON_ONLY_CODE: &str = "caller.person_only";
const AGENT_ONLY_CODE: &str = "knowledge.agent_only";
const CONTEXT_CHANGED_CODE: &str = "knowledge.context_changed";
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
    let row = PersonalContextRepository::builder()
        .connection(tx)
        .build()
        .doc_for_revision(
            (tenant_id, authorized.space.id, person_id),
            (person.context_owner, current_revision),
        )
        .await?;
    // TODO(#986): Hydrate pending private proposals for human callers in the proposal workflow.
    let proposals = (!caller.is_agent()).then(Vec::new);
    let Some(row) = row else {
        return Ok(GetPersonalContextResult {
            approved_by: None,
            disclosure: PERSONAL_CONTEXT_DISCLOSURE,
            proposals,
            revision: current_revision.to_string(),
            text: None,
            updated_at: None,
            writer: None,
        });
    };
    let writer = resolve_saved_writer(state, tx, (&person, &row)).await?;
    let approved_by = resolve_approver(tx, tenant_id, row.approved_by_person_id).await?;
    Ok(GetPersonalContextResult {
        approved_by,
        disclosure: PERSONAL_CONTEXT_DISCLOSURE,
        proposals,
        revision: current_revision.to_string(),
        text: Some(row.text),
        updated_at: Some(ApiTime(row.updated_at.with_timezone(&Utc))),
        writer: Some(writer),
    })
}

async fn apply_set_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedPersonalContext,
    (revision_input, proposal_id, sanitized): (
        &str,
        Option<String>,
        crate::SanitizedPersonalContext,
    ),
) -> Result<SetPersonalContextResult, PersonalContextError> {
    let current_revision = locked
        .human_member
        .context_revision
        .ok_or(PersonalContextError::NotFound)?;
    if stored_id(revision_input) != Some(current_revision) {
        return Err(PersonalContextError::RevisionChanged);
    }
    if caller.is_agent() && proposal_id.is_some() {
        // TODO(#986): Match pending proposals for chat agreement in the proposal workflow; reject unmatched IDs safely.
        return Err(PersonalContextError::ProposalNotFound);
    }
    let active_doc = locked.doc.as_ref().filter(|row| {
        row.context_owner == locked.person.context_owner && row.revision == current_revision
    });
    if let Some(existing) = active_doc
        && existing.text == sanitized.text
    {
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
        return Ok(SetPersonalContextResult {
            approved_by,
            changed: false,
            erasure_entry_id: None,
            outcome: "done",
            removed: sanitized.removed,
            revision: current_revision.to_string(),
            updated_at: ApiTime(existing.updated_at.with_timezone(&Utc)),
            writer,
        });
    }
    persist_changed_personal_context(write, caller, locked, current_revision, sanitized).await
}

async fn persist_changed_personal_context(
    write: &mut Write<'_>,
    caller: &Caller,
    locked: LockedPersonalContext,
    current_revision: Uuid,
    sanitized: crate::SanitizedPersonalContext,
) -> Result<SetPersonalContextResult, PersonalContextError> {
    write.commit_agent_write_charge().await??;
    let active_doc_exists = has_active_doc(&locked, current_revision);
    let active_proposal_exists = locked.proposals.iter().any(|row| {
        row.context_owner == locked.person.context_owner && row.revision == current_revision
    });
    let needs_erasure = active_doc_exists || active_proposal_exists;
    let registry = if needs_erasure {
        Some(write.personal_context_erasure()?.registry().clone())
    } else {
        None
    };
    let now = stored_time(write.state().now_millis()?)?;
    let new_revision = Uuid::now_v7();
    let writer_agent_id = caller.agent_id();
    let keys = (locked.space.tenant_id, locked.space.id, locked.person.id);
    let repo = PersonalContextRepository::builder()
        .connection(write.transaction())
        .build();
    repo.upsert_doc(doc::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(keys.0),
        space_id: Set(keys.1),
        person_id: Set(keys.2),
        context_owner: Set(locked.person.context_owner),
        revision: Set(new_revision),
        text: Set(sanitized.text),
        writer_agent_id: Set(writer_agent_id),
        approved_by_person_id: Set(None),
        created_at: Set(now),
        updated_at: Set(now),
    })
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
            "There is no saved Personal context.".to_owned(),
        ));
    }
    if !confirm {
        return Err(PersonalContextError::ConfirmRequired(
            PersonalContextDeletePreview {
                effect: format!(
                    "Delete your Personal context and discard any pending proposal in {}? Changes already sent to Knowledge stay there.",
                    locked.space.name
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

fn has_active_doc(locked: &LockedPersonalContext, current_revision: Uuid) -> bool {
    locked.doc.as_ref().is_some_and(|row| {
        row.context_owner == locked.person.context_owner && row.revision == current_revision
    })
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
    let (human_member, agent_member) =
        verify_locked_members(tx, caller, person_id, agent_id, members).await?;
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
    tx: &DatabaseTransaction,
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
        refuse_membership(tx, caller, agent_row).await?;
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
    let authorized = check_space_unlocked(access, caller, space_ref, READ_ROLES).await?;
    verify_personal_context_access(state, tx, caller).await?;
    check_caller_kind(tx, caller, action).await?;
    check_personal_context_role(authorized.role, &authorized.space.name, action)?;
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
            "Personal tokens can't use Personal context. Use your own CLI sign-in.".to_owned(),
        )),
        PersonalContextAccess::Ineligible(IneligibleReason::AgentAudience) => Err(rule_refusal(
            AGENT_AUDIENCE_CODE,
            "This connection can't use Personal context. Use a personal tool that posts only to you."
                .to_owned(),
        )),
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
        return Err(rule_refusal(
            PERSON_ONLY_CODE,
            format!("Only {} can {clause}.", person.name),
        ));
    }
    if !caller.is_agent() && action == PersonalContextAction::Propose {
        return Err(rule_refusal(
            AGENT_ONLY_CODE,
            "Only a personal agent can suggest a private change. Save your text directly."
                .to_owned(),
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
            format!(
                "Viewer in {space_name} · set by {space_name}. You can only read Personal context."
            ),
        ));
    }
    Ok(())
}

const fn effective_role_for_personal_context(base_role: SpaceRole) -> SpaceRole {
    // TODO(#784): Apply space/member personal-context Viewer cap once #784 lands.
    base_role
}

const fn check_personal_context_space_state(
    _space: &space::Model,
    _caller: &Caller,
    _action: PersonalContextAction,
) -> Result<(), PersonalContextError> {
    // TODO(#671): Refuse archived/held spaces (allowing person read/delete/decline, and refusing agents on archived with "<Space> is archived. You can't do that here.").
    Ok(())
}

async fn check_tombstones(
    tx: &DatabaseTransaction,
    caller: &Caller,
    (tenant_id, space_id, context_owner, revision): (Uuid, Uuid, Uuid, Uuid),
) -> Result<(), PersonalContextError> {
    let mut scopes = Vec::with_capacity(5);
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
    scopes.push(Scope {
        kind: ScopeKind::PersonalContext,
        id: context_owner,
    });
    scopes.push(Scope {
        kind: ScopeKind::PersonalContext,
        id: revision,
    });
    if !covering_tombstones(tx, &scopes).await?.is_empty() {
        return Err(PersonalContextError::NotFound);
    }
    Ok(())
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
            "Read your Personal context first.".to_owned(),
        )
    })
}

fn parse_id(raw: &str) -> Result<Uuid, PersonalContextError> {
    stored_id(raw).ok_or(PersonalContextError::NotFound)
}

fn rule_refusal(code: &'static str, sentence: String) -> PersonalContextError {
    PersonalContextError::Caller(CallerError::Refused(Refusal {
        kind: RefusalKind::Rule,
        code,
        sentence,
    }))
}

fn validation_error(
    field: &'static str,
    code: &'static str,
    detail: String,
) -> PersonalContextError {
    PersonalContextError::Validation {
        code,
        detail,
        field,
        removed: Vec::new(),
    }
}
