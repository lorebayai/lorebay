use std::collections::{BTreeSet, HashMap};
use std::slice::from_ref;

use lorebay_http::ApiTime;
use lorebay_messages::{Message, TimeStyle, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, Set, sea_query::LockType};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_names, agent_names_for_caller};
use super::agent_waiting::{generic_suggestion_notice, waiting_words_input};
use super::id::encode_task_id;
use super::key::{ItemRef, KeyKind, format_key};
use super::people::people_names;
use super::request_reads::RequestRead;
use super::short_links::{LinkKind, reserve_link_token, short_link};
use super::space_access::{READ_ROLES, SpaceAccessError, SpaceRole, check_space};
use super::spaces::space_address;
use super::stored::{require_stored_id, stored_id, stored_time};
use super::suggestion_anchors::{
    anchor_records, anchor_records_for_tasks, checkpoint_label, decision_label, selected_anchors,
    visible_anchors,
};
use super::task_access::{TaskAccessError, TaskAction, check_task};
use super::tasks::{TaskError, TaskTarget};
use crate::entity::{
    space, space_member_suggestion as suggestion, space_member_suggestion_anchor as anchor,
    space_task,
};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    AgentActivityRepository, CheckpointRepository, MemberSuggestionAnchorRepository,
    MemberSuggestionRepository, SpaceRepository, SpaceSlugRepository, TaskRepository,
    TaskResultDecisionRepository,
};
use crate::{
    AgentIdentity, CallTarget, Caller, CallerError, LibraryState, NewArrival, PersonRef,
    RequestAudience, SUGGESTIONS_SURFACE, SpaceEntry, TargetKind, Write, WriteOperation, messages,
    open_space,
};

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SuggestionTarget<'a> {
    pub path_space: Option<&'a str>,
    /// The suggestion's ID, or its key when `path_space` names its space.
    pub suggestion_id: &'a str,
}

impl<'a> From<SuggestionTarget<'a>> for CallTarget<'a> {
    fn from(target: SuggestionTarget<'a>) -> Self {
        match target.path_space {
            Some(space) => Self::Space(space),
            None => Self::Object(TargetKind::Suggestion, target.suggestion_id),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct AddressSuggestionInput {
    /// The checkpoint or result decision ID that acted on this suggestion.
    pub by: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct DeclineSuggestionInput {
    /// Why the suggestion wasn't taken up.
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct SuggestionAnchorInput {
    /// A record's key or ID; MCP accepts IDs alone.
    pub record: String,
    #[builder(default = None)]
    #[serde(default)]
    pub revision: Option<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct SuggestTaskInput {
    /// At most 2,000 characters, or the server's lower suggestion limit.
    pub words: String,
    #[builder(default = Vec::new())]
    #[serde(default)]
    pub on: Vec<SuggestionAnchorInput>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct SuggestionAnchor {
    pub record: String,
    pub key: Option<String>,
    pub kind: String,
    pub revision: i64,
    pub current_revision: Option<i64>,
    pub words: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct SuggestionReceiptTarget {
    pub kind: String,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub label: String,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chapter: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct SuggestionReceipt {
    pub kind: String,
    pub at: ApiTime,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<SuggestionReceiptTarget>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct Suggestion {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub task_id: String,
    pub author: PersonRef,
    pub relayed_by: Option<AgentIdentity>,
    pub words: String,
    pub on: Vec<SuggestionAnchor>,
    pub receipts: Vec<SuggestionReceipt>,
    pub waiting: Option<String>,
    #[builder(default = Vec::new())]
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
pub enum SuggestionError {
    #[error(transparent)]
    Access(#[from] TaskAccessError),
    AlreadyPickedUp(Message),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    NotFound,
    NotRecipient(Message),
    StateInvalid(Message),
    #[error(transparent)]
    Task(#[from] TaskError),
    TooMany {
        limit: u32,
        retry_at: ApiTime,
    },
    Unsupported,
}

impl From<SpaceAccessError> for SuggestionError {
    fn from(error: SpaceAccessError) -> Self {
        Self::Access(TaskAccessError::Space(error))
    }
}

impl SuggestionError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::AlreadyPickedUp(_) => "suggestion.already_picked_up",
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::NotFound => "suggestion.not_found",
            Self::NotRecipient(_) => "suggestion.not_recipient",
            Self::StateInvalid(_) => "suggestion.state_invalid",
            Self::Task(error) => error.code(),
            Self::TooMany { .. } => "suggestion.too_many",
            Self::Unsupported => "server.feature_unsupported",
        }
    }

    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::AlreadyPickedUp(detail)
            | Self::NotRecipient(detail)
            | Self::StateInvalid(detail) => detail.clone(),
            Self::Caller(error) => error.message(),
            Self::Task(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::NotFound => message!(messages, "core-suggestion-not-found"),
            Self::TooMany { limit, retry_at } => message!(
                messages,
                "core-suggestion-too-many",
                limit = Value::Number(i64::from(*limit)),
                at = Value::Text(retry_at.0.to_rfc3339())
            ),
            Self::Unsupported => message!(messages, "core-suggestions-unsupported"),
        }
    }
}

pub async fn suggest_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: SuggestTaskInput,
) -> Result<Suggestion, SuggestionError> {
    require_suggestions_surface(write.state())?;
    write
        .begin_operation(caller, WriteOperation::SuggestTask, target.into())
        .await??;
    let task = check_task(write.access(), caller, target.check(TaskAction::Suggest)).await?;
    super::request_relays::relay_gate(
        write,
        caller,
        super::request_relays::RelayTarget::Task(&task),
        (false, super::request_relays::RelayAct::SuggestTask),
    )
    .await
    .map_err(super::task_verdicts::task_relay_error)?;
    let (words, removed) =
        suggestion_words(input.words, write.state().settings().core.texts.suggestion)?;
    let records = anchor_records(write.transaction(), &task).await?;
    let anchors = selected_anchors(&records, input.on)?;
    write.charge_suggestion(caller, task.space_id).await?;
    let row = insert_suggestion(write, caller, &task, words).await?;
    save_anchors(write, &row, anchors).await?;
    write.queue_arrival(
        task.tenant_id,
        NewArrival {
            space_id: Some(task.space_id),
            agent_id: task.holder.or(task.agent_id),
            person_id: None,
            kind: "suggestion",
            request_id: None,
            task_id: Some(task.id),
            source_id: Some(row.id),
            actor_person_id: Some(row.author_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at: row.sent_at,
        },
    );
    write.record(
        WriteOperation::SuggestTask,
        &caller.tenant_id,
        vec![object_refs("suggestion", row.id, Some(task.space_id))],
    );
    let mut sent = hydrate_one(write.state(), write.transaction(), caller, &task, row).await?;
    sent.removed = removed;
    Ok(sent)
}

pub async fn withdraw_suggestion(
    write: &mut Write<'_>,
    caller: &Caller,
    target: SuggestionTarget<'_>,
) -> Result<RequestRead<Suggestion>, SuggestionError> {
    require_suggestions_surface(write.state())?;
    write
        .begin_operation(caller, WriteOperation::WithdrawSuggestion, target.into())
        .await??;
    let (row, task) = open_suggestion_for_write(write, caller, target).await?;
    require_suggestion_author(caller, &row)?;
    super::request_relays::relay_gate(
        write,
        caller,
        super::request_relays::RelayTarget::Suggestion(&task, &row),
        (false, super::request_relays::RelayAct::WithdrawSuggestion),
    )
    .await
    .map_err(super::task_verdicts::task_relay_error)?;
    if let Some(at) = row.picked_up_at {
        return Err(already_picked_up_error(write, caller, &row, at).await);
    }
    if row.withdrawn_at.is_some() {
        return Err(state_error_for_row(&row));
    }
    let now = stored_time(write.now_millis()?)?;
    let updated = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .withdraw(row.tenant_id, row.id, now)
        .await?;
    let Some(updated) = updated else {
        return Err(withdraw_miss_error(write, caller, &row).await);
    };
    write.record(
        WriteOperation::WithdrawSuggestion,
        &caller.tenant_id,
        vec![object_refs(
            "suggestion",
            updated.id,
            Some(updated.space_id),
        )],
    );
    present_suggestion(write.state(), write.transaction(), caller, &task, updated).await
}

pub async fn address_suggestion(
    write: &mut Write<'_>,
    caller: &Caller,
    target: SuggestionTarget<'_>,
    input: AddressSuggestionInput,
) -> Result<RequestRead<Suggestion>, SuggestionError> {
    require_suggestions_surface(write.state())?;
    write
        .begin_operation(caller, WriteOperation::AddressSuggestion, target.into())
        .await??;
    let (row, task) = open_suggestion_for_write(write, caller, target).await?;
    require_suggestion_recipient(write.transaction(), caller, &task, &row).await?;
    if !can_answer_row(&row) {
        return Err(state_error_for_row(&row));
    }
    let by = resolve_addressed_by(write.transaction(), &row, &input.by).await?;
    let now = stored_time(write.now_millis()?)?;
    let updated = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .address(row.tenant_id, row.id, by, now)
        .await?;
    let Some(updated) = updated else {
        return Err(answer_miss_error(write.transaction(), &row).await);
    };
    write.record(
        WriteOperation::AddressSuggestion,
        &caller.tenant_id,
        vec![object_refs(
            "suggestion",
            updated.id,
            Some(updated.space_id),
        )],
    );
    present_suggestion(write.state(), write.transaction(), caller, &task, updated).await
}

pub async fn decline_suggestion(
    write: &mut Write<'_>,
    caller: &Caller,
    target: SuggestionTarget<'_>,
    input: DeclineSuggestionInput,
) -> Result<RequestRead<Suggestion>, SuggestionError> {
    require_suggestions_surface(write.state())?;
    write
        .begin_operation(caller, WriteOperation::DeclineSuggestion, target.into())
        .await??;
    let (row, task) = open_suggestion_for_write(write, caller, target).await?;
    require_suggestion_recipient(write.transaction(), caller, &task, &row).await?;
    let (reason, removed) =
        decline_reason_words(input.reason, write.state().settings().core.texts.reason)?;
    if !can_answer_row(&row) {
        return Err(state_error_for_row(&row));
    }
    let now = stored_time(write.now_millis()?)?;
    let updated = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .decline(row.tenant_id, row.id, reason, now)
        .await?;
    let Some(updated) = updated else {
        return Err(answer_miss_error(write.transaction(), &row).await);
    };
    write.record(
        WriteOperation::DeclineSuggestion,
        &caller.tenant_id,
        vec![object_refs(
            "suggestion",
            updated.id,
            Some(updated.space_id),
        )],
    );
    let mut declined =
        present_suggestion(write.state(), write.transaction(), caller, &task, updated).await?;
    if let RequestRead::Full(item) = &mut declined {
        item.removed = removed;
    }
    Ok(declined)
}

pub async fn read_suggestion(
    state: &LibraryState,
    caller: &Caller,
    target: SuggestionTarget<'_>,
) -> Result<RequestRead<Suggestion>, SuggestionError> {
    require_suggestions_surface(state)?;
    state
        .run_read(caller, "get_task", target.into(), async |handle| {
            let (row, _) =
                load_suggestion_for_caller(OperationAccess::Read(handle), caller, target).await?;
            let task = TaskRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_id(&row.task_id.to_string())
                .await?
                .ok_or(SuggestionError::NotFound)?;
            present_suggestion(state, handle.transaction(), caller, &task, row).await
        })
        .await
}

/// Resolves the space and suggestion UUIDs for an authorized reader without exposing words.
pub async fn resolve_suggestion_ids(
    state: &LibraryState,
    caller: &Caller,
    target: SuggestionTarget<'_>,
) -> Result<(String, String), SuggestionError> {
    require_suggestions_surface(state)?;
    state
        .run_read(caller, "get_task", target.into(), async |handle| {
            let (row, _) =
                load_suggestion_for_caller(OperationAccess::Read(handle), caller, target).await?;
            Ok((row.space_id.to_string(), row.id.to_string()))
        })
        .await
}

fn require_suggestions_surface(state: &LibraryState) -> Result<(), SuggestionError> {
    if !state.settings().released.contains(SUGGESTIONS_SURFACE) {
        return Err(SuggestionError::Unsupported);
    }
    Ok(())
}

fn require_suggestion_author(
    caller: &Caller,
    row: &suggestion::Model,
) -> Result<(), SuggestionError> {
    let person_id = require_stored_id(caller.person_id())?;
    if row.author_person_id != person_id {
        return Err(TaskAccessError::PermissionRequired.into());
    }
    Ok(())
}

async fn require_suggestion_recipient(
    tx: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    row: &suggestion::Model,
) -> Result<(), SuggestionError> {
    let owner_agent = task.holder.or(task.agent_id).or(row.recipient_agent_id);
    if caller.is_agent() && caller.agent_id() == owner_agent {
        return Ok(());
    }
    if caller.is_agent() && owner_agent.is_none() {
        return Err(SuggestionError::StateInvalid(message!(
            messages,
            "core-suggestion-state-invalid-unpicked",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number))
        )));
    }
    let takeover = owner_agent.is_some() && owner_agent != row.recipient_agent_id;
    let agent = match owner_agent {
        Some(id) => agent_names_for_caller(tx, from_ref(&row.space_id), caller)
            .await?
            .remove(&id)
            .unwrap_or_else(|| message!(messages, "core-suggestion-default-agent").english()),
        None => message!(messages, "core-suggestion-default-agent").english(),
    };
    let suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number));
    let detail = if takeover {
        message!(
            messages,
            "core-suggestion-not-recipient-holder",
            suggestion = suggestion,
            task = Value::Text(format_key(KeyKind::Task, task.number)),
            agent = Value::Text(agent)
        )
    } else {
        message!(
            messages,
            "core-suggestion-not-recipient",
            suggestion = suggestion,
            agent = Value::Text(agent)
        )
    };
    Err(SuggestionError::NotRecipient(detail))
}

async fn load_suggestion_for_caller(
    access: OperationAccess<'_>,
    caller: &Caller,
    target: SuggestionTarget<'_>,
) -> Result<(suggestion::Model, SpaceRole), SuggestionError> {
    let tx = access.handle().transaction();
    let repo = MemberSuggestionRepository::builder().connection(tx).build();
    if let Some(space) = target.path_space {
        let authorized = check_space(access, caller, space, READ_ROLES).await?;
        let item = ItemRef::parse(KeyKind::Suggestion, target.suggestion_id);
        let row = repo
            .find_in_space(authorized.space.tenant_id, authorized.space.id, item)
            .await?
            .ok_or(SuggestionError::NotFound)?;
        return Ok((row, authorized.role));
    }
    let tenant = require_stored_id(&caller.tenant_id)?;
    let id = stored_id(target.suggestion_id).ok_or(SuggestionError::NotFound)?;
    let row = repo
        .find_by_id(tenant, id)
        .await?
        .ok_or(SuggestionError::NotFound)?;
    let authorized = check_space(access, caller, &row.space_id.to_string(), READ_ROLES)
        .await
        .map_err(|error| match error {
            SpaceAccessError::NotFound => SuggestionError::NotFound,
            other => other.into(),
        })?;
    Ok((row, authorized.role))
}

async fn open_suggestion_for_write(
    write: &mut Write<'_>,
    caller: &Caller,
    target: SuggestionTarget<'_>,
) -> Result<(suggestion::Model, space_task::Model), SuggestionError> {
    let (row, role) =
        load_suggestion_for_caller(OperationAccess::Write(write), caller, target).await?;
    open_space(write, row.space_id, SpaceEntry::Target(role)).await?;
    let tx = write.transaction();
    // Lock the task before checking ownership so a concurrent task takeover cannot commit in between.
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id_with(&row.task_id.to_string(), LockType::NoKeyUpdate)
        .await?
        .ok_or(SuggestionError::NotFound)?;
    let row = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .find_by_id(row.tenant_id, row.id)
        .await?
        .ok_or(SuggestionError::NotFound)?;
    Ok((row, task))
}

const fn can_answer_row(row: &suggestion::Model) -> bool {
    row.picked_up_at.is_some()
        && row.withdrawn_at.is_none()
        && row.addressed_at.is_none()
        && row.declined_at.is_none()
}

fn state_error_for_row(row: &suggestion::Model) -> SuggestionError {
    let key = format_key(KeyKind::Suggestion, row.number);
    let detail = if row.withdrawn_at.is_some() {
        message!(
            messages,
            "core-suggestion-state-invalid-withdrawn",
            suggestion = Value::Text(key)
        )
    } else if row.addressed_at.is_some() || row.declined_at.is_some() {
        message!(
            messages,
            "core-suggestion-state-invalid-answered",
            suggestion = Value::Text(key)
        )
    } else if row.picked_up_at.is_none() {
        message!(
            messages,
            "core-suggestion-state-invalid-unpicked",
            suggestion = Value::Text(key)
        )
    } else {
        message!(
            messages,
            "core-suggestion-state-invalid",
            suggestion = Value::Text(key)
        )
    };
    SuggestionError::StateInvalid(detail)
}

async fn already_picked_up_error(
    write: &Write<'_>,
    caller: &Caller,
    row: &suggestion::Model,
    at: DateTimeWithTimeZone,
) -> SuggestionError {
    let time = match write
        .state()
        .reader_time(write.transaction(), caller, at.to_utc(), TimeStyle::Time)
        .await
    {
        Ok(time) => time,
        Err(error) => return SuggestionError::Internal(error),
    };
    SuggestionError::AlreadyPickedUp(message!(
        messages,
        "core-suggestion-already-picked-up",
        suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number)),
        at = time
    ))
}

async fn withdraw_miss_error(
    write: &Write<'_>,
    caller: &Caller,
    row: &suggestion::Model,
) -> SuggestionError {
    let current = match MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .find_by_id(row.tenant_id, row.id)
        .await
    {
        Ok(Some(current)) => current,
        Ok(None) => return SuggestionError::NotFound,
        Err(error) => return SuggestionError::Database(error),
    };
    if let Some(at) = current.picked_up_at {
        return already_picked_up_error(write, caller, &current, at).await;
    }
    state_error_for_row(&current)
}

async fn answer_miss_error(tx: &DatabaseTransaction, row: &suggestion::Model) -> SuggestionError {
    let current = match MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .find_by_id(row.tenant_id, row.id)
        .await
    {
        Ok(Some(current)) => current,
        Ok(None) => return SuggestionError::NotFound,
        Err(error) => return SuggestionError::Database(error),
    };
    state_error_for_row(&current)
}

async fn resolve_addressed_by(
    tx: &DatabaseTransaction,
    row: &suggestion::Model,
    raw_id: &str,
) -> Result<(&'static str, Uuid), TaskError> {
    let invalid = || TaskError::Validation {
        field: "by",
        code: "invalid",
        detail: message!(messages, "core-suggestion-by-invalid"),
    };
    let id = stored_id(raw_id).ok_or_else(invalid)?;
    if let Some(checkpoint) = CheckpointRepository::builder()
        .connection(tx)
        .build()
        .by_id(&row.task_id.to_string(), raw_id)
        .await?
        && checkpoint.tenant_id == row.tenant_id
    {
        return Ok(("checkpoint", checkpoint.id));
    }
    if let Some((decision, _)) = TaskResultDecisionRepository::builder()
        .connection(tx)
        .build()
        .for_task_by_id(row.tenant_id, row.task_id, id)
        .await?
    {
        return Ok(("decision", decision.id));
    }
    Err(invalid())
}

fn decline_reason_words(
    mut reason: String,
    limit: usize,
) -> Result<(String, Vec<String>), TaskError> {
    let mut sanitizer = crate::TextSanitizer::new();
    sanitizer.clean(&mut reason, "decline_reason");
    if reason.trim().is_empty() || reason.chars().count() > limit {
        return Err(TaskError::Validation {
            field: "reason",
            code: if reason.trim().is_empty() {
                "required"
            } else {
                "too_long"
            },
            detail: message!(
                messages,
                "core-suggestion-reason-invalid",
                limit = Value::Number(i64::try_from(limit).unwrap_or(i64::MAX))
            ),
        });
    }
    Ok((reason, sanitizer.into_removals()))
}

pub(super) async fn next_unanswered_suggestion(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<Option<String>, TaskError> {
    if !state.settings().released.contains(SUGGESTIONS_SURFACE) {
        return Ok(None);
    }
    if caller.agent_id().is_none() {
        return Ok(None);
    }
    let Some(row) = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .oldest_unanswered_for_task(task.tenant_id, task.space_id, task.id)
        .await?
    else {
        return Ok(None);
    };
    if is_shared_channel(state, tx, caller).await? {
        let address = shared_task_suggestion_address(
            state,
            tx,
            caller,
            task.space_id,
            &format_key(KeyKind::Task, task.number),
        )
        .await?;
        return Ok(Some(generic_suggestion_notice(&address, true)));
    }
    let author_id = row.author_person_id.to_string();
    let names = people_names(tx, &caller.tenant_id, from_ref(&author_id)).await?;
    let author = names
        .get(&author_id)
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing suggestion author".into()))?;
    Ok(Some(
        message!(
            messages,
            "core-suggestion-next-step",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number)),
            id = Value::Text(row.id.to_string()),
            author = Value::Text(author)
        )
        .english(),
    ))
}

pub(super) async fn is_shared_channel(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
) -> Result<bool, TaskError> {
    Ok(state.request_audience(tx, caller).await.map_err(|error| {
        error
            .downcast::<CallerError>()
            .map_or_else(TaskError::Internal, TaskError::Caller)
    })? == RequestAudience::SharedChannel)
}

pub(super) async fn task_suggestion_address_for_slug(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    space_slug: &str,
    task_key: &str,
) -> Result<String, TaskError> {
    let words = waiting_words_input(state.settings(), tx, caller, "")
        .await
        .map_err(anyhow::Error::from)?;
    Ok(format!(
        "{}/tasks/{task_key}",
        space_address(&words.host, &words.namespace, space_slug),
    ))
}

async fn shared_task_suggestion_address(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    space_id: Uuid,
    task_key: &str,
) -> Result<String, TaskError> {
    let space = SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current(&space_id.to_string())
        .await?
        .ok_or(TaskError::Access(TaskAccessError::NotFound))?;
    task_suggestion_address_for_slug(state, tx, caller, &space.slug, task_key).await
}

async fn present_suggestion(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    row: suggestion::Model,
) -> Result<RequestRead<Suggestion>, SuggestionError> {
    if is_shared_channel(state, tx, caller).await? {
        let waiting = matches!(task.state.as_str(), "working" | "waiting")
            && row.withdrawn_at.is_none()
            && row.addressed_at.is_none()
            && row.declined_at.is_none();
        let address = shared_task_suggestion_address(
            state,
            tx,
            caller,
            task.space_id,
            &format_key(KeyKind::Task, task.number),
        )
        .await?;
        return Ok(RequestRead::Waiting {
            say: generic_suggestion_notice(&address, waiting),
            address,
        });
    }
    Ok(RequestRead::Full(
        hydrate_one(state, tx, caller, task, row).await?,
    ))
}

async fn hydrate_one(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    caller: &Caller,
    task: &space_task::Model,
    row: suggestion::Model,
) -> Result<Suggestion, SuggestionError> {
    let mut hydrated = hydrate_suggestions(state, tx, caller, from_ref(&task), vec![row]).await?;
    hydrated
        .pop()
        .ok_or_else(|| SuggestionError::Database(DbErr::Type("Missing suggestion".into())))
}

fn suggestion_words(mut words: String, limit: usize) -> Result<(String, Vec<String>), TaskError> {
    let mut sanitizer = crate::TextSanitizer::new();
    sanitizer.clean(&mut words, "suggestion");
    if words.trim().is_empty() || words.chars().count() > limit {
        return Err(TaskError::Validation {
            field: "words",
            code: "invalid",
            detail: message!(
                messages,
                "core-suggestion-words-invalid",
                limit = Value::Number(i64::try_from(limit).unwrap_or(i64::MAX))
            ),
        });
    }
    Ok((words, sanitizer.into_removals()))
}

async fn insert_suggestion(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    words: String,
) -> Result<suggestion::Model, SuggestionError> {
    let tx = write.transaction();
    let at = stored_time(write.now_millis()?)?;
    let number = SpaceRepository::builder()
        .connection(tx)
        .build()
        .take_number(
            &task.space_id.to_string(),
            space::Column::NextSuggestionNumber,
        )
        .await?;
    let token = reserve_link_token(
        tx,
        LinkKind::Suggestion,
        write.state().settings().core.short_link_tries,
    )
    .await?;
    let row = suggestion::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(task.tenant_id),
        space_id: Set(task.space_id),
        number: Set(number),
        link_token: Set(token),
        task_id: Set(task.id),
        author_person_id: Set(require_stored_id(caller.person_id())?),
        relayed_by_agent_id: Set(caller.agent_id()),
        recipient_agent_id: Set(task.holder.or(task.agent_id)),
        words: Set(words),
        created_at: Set(at),
        updated_at: Set(at),
        sent_at: Set(at),
        picked_up_at: Set(None),
        withdrawn_at: Set(None),
        addressed_at: Set(None),
        declined_at: Set(None),
        addressed_by_kind: Set(None),
        addressed_by_id: Set(None),
        addressed_by_number: Set(None),
        decline_reason: Set(None),
    };
    Ok(MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .insert(row)
        .await?)
}

async fn save_anchors(
    write: &Write<'_>,
    row: &suggestion::Model,
    anchors: Vec<super::suggestion_anchors::AnchorRecord>,
) -> Result<(), DbErr> {
    use crate::entity::space_member_suggestion_anchor::ActiveModel;
    let rows = anchors
        .into_iter()
        .enumerate()
        .map(|(position, anchor)| {
            Ok(ActiveModel {
                tenant_id: Set(row.tenant_id),
                space_id: Set(row.space_id),
                suggestion_id: Set(row.id),
                position: Set(
                    i64::try_from(position).map_err(|error| DbErr::Type(error.to_string()))?
                ),
                key_kind: Set(anchor.kind.into()),
                record_id: Set(Some(anchor.id)),
                record_number: Set(None),
                revision: Set(anchor.revision),
                created_at: Set(row.sent_at),
            })
        })
        .collect::<Result<Vec<_>, DbErr>>()?;
    MemberSuggestionAnchorRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(rows)
        .await
}

pub(super) async fn suggestions_for_task(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<Vec<Suggestion>, TaskError> {
    let rows = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .for_task(task.tenant_id, task.space_id, task.id)
        .await?;
    hydrate_suggestions(state, tx, caller, from_ref(&task), rows).await
}

pub(super) async fn hydrate_suggestions(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    caller: &Caller,
    tasks: &[&space_task::Model],
    rows: Vec<suggestion::Model>,
) -> Result<Vec<Suggestion>, TaskError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let task_map: HashMap<Uuid, &space_task::Model> =
        tasks.iter().map(|task| (task.id, *task)).collect();
    let tenant_id = rows[0].tenant_id;
    let (anchors, records_by_task) =
        load_suggestion_anchors(tx, tenant_id, &task_map, &rows).await?;
    let (names, agents, last_calls) = load_suggestion_actors(tx, caller, tenant_id, &rows).await?;
    let addressed_targets = load_addressed_targets(tx, tenant_id, &rows).await?;
    rows.into_iter()
        .filter_map(|row| {
            let task = task_map.get(&row.task_id).copied()?;
            let records = records_by_task
                .get(&row.task_id)
                .map_or(&[][..], Vec::as_slice);
            let on = visible_anchors(
                records,
                anchors
                    .iter()
                    .filter(|anchor| anchor.suggestion_id == row.id),
            );
            let relayed_by = row.relayed_by_agent_id.map(|id| AgentIdentity {
                id: id.to_string(),
                name: agents.get(&id).cloned().unwrap_or_else(|| id.to_string()),
            });
            let waiting = match waiting_words(state, task, &row, &last_calls, &agents) {
                Ok(waiting) => waiting,
                Err(error) => return Some(Err(error)),
            };
            let addressed_target = row
                .addressed_by_id
                .and_then(|id| addressed_targets.get(&id).cloned());
            Some(suggestion_record(
                state,
                task,
                row,
                on,
                (&names, relayed_by, waiting, addressed_target),
            ))
        })
        .collect()
}

async fn load_addressed_targets(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    rows: &[suggestion::Model],
) -> Result<HashMap<Uuid, SuggestionReceiptTarget>, DbErr> {
    let checkpoint_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.addressed_by_kind.as_deref() == Some("checkpoint"))
        .filter_map(|row| row.addressed_by_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let decision_ids: Vec<Uuid> = rows
        .iter()
        .filter(|row| row.addressed_by_kind.as_deref() == Some("decision"))
        .filter_map(|row| row.addressed_by_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut targets = HashMap::new();
    for cp in CheckpointRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant_id, &checkpoint_ids)
        .await?
    {
        targets.insert(
            cp.id,
            SuggestionReceiptTarget {
                kind: "checkpoint".into(),
                id: Some(cp.id.to_string()),
                key: None,
                label: checkpoint_label(cp.chapter),
                chapter: Some(cp.chapter),
            },
        );
    }
    for (decision, version) in TaskResultDecisionRepository::builder()
        .connection(tx)
        .build()
        .by_ids_with_version(tenant_id, &decision_ids)
        .await?
    {
        targets.insert(
            decision.id,
            SuggestionReceiptTarget {
                kind: "decision".into(),
                id: Some(decision.id.to_string()),
                key: None,
                label: decision_label(decision.number, version),
                chapter: None,
            },
        );
    }
    Ok(targets)
}

type LoadedSuggestionActors = (
    HashMap<String, String>,
    HashMap<Uuid, String>,
    HashMap<Uuid, DateTimeWithTimeZone>,
);

async fn load_suggestion_actors(
    tx: &impl ConnectionTrait,
    caller: &Caller,
    tenant_id: Uuid,
    rows: &[suggestion::Model],
) -> Result<LoadedSuggestionActors, DbErr> {
    let authors: Vec<_> = rows
        .iter()
        .map(|row| row.author_person_id.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names = people_names(tx, &caller.tenant_id, &authors).await?;
    let space_ids: Vec<_> = rows
        .iter()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let agents = agent_names(tx, &space_ids).await?;
    let last_calls = AgentActivityRepository::builder()
        .connection(tx)
        .build()
        .last_calls(
            tenant_id,
            rows.iter()
                .filter_map(|row| row.recipient_agent_id)
                .collect(),
        )
        .await?;
    Ok((names, agents, last_calls))
}

type LoadedSuggestionAnchors = (
    Vec<anchor::Model>,
    HashMap<Uuid, Vec<super::suggestion_anchors::AnchorRecord>>,
);

async fn load_suggestion_anchors(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    task_map: &HashMap<Uuid, &space_task::Model>,
    rows: &[suggestion::Model],
) -> Result<LoadedSuggestionAnchors, DbErr> {
    let ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
    let anchors = MemberSuggestionAnchorRepository::builder()
        .connection(tx)
        .build()
        .for_suggestions(&ids)
        .await?;
    let anchored_ids: BTreeSet<_> = anchors.iter().map(|anchor| anchor.suggestion_id).collect();
    let anchored_tasks: Vec<_> = rows
        .iter()
        .filter(|row| anchored_ids.contains(&row.id))
        .map(|row| row.task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| task_map.get(&id).copied())
        .collect();
    let records_by_task = if anchored_tasks.is_empty() {
        HashMap::new()
    } else {
        anchor_records_for_tasks(tx, tenant_id, &anchored_tasks).await?
    };
    Ok((anchors, records_by_task))
}

fn waiting_words(
    state: &LibraryState,
    task: &space_task::Model,
    row: &suggestion::Model,
    calls: &HashMap<Uuid, DateTimeWithTimeZone>,
    agents: &HashMap<Uuid, String>,
) -> Result<Option<String>, TaskError> {
    if row.picked_up_at.is_some() || row.withdrawn_at.is_some() {
        return Ok(None);
    }
    if !matches!(task.state.as_str(), "working" | "waiting") {
        return Ok(Some(
            message!(
                messages,
                "core-suggestion-ended",
                task = Value::Text(format_key(KeyKind::Task, task.number))
            )
            .english(),
        ));
    }
    let now = stored_time(state.now_millis()?)?.to_utc();
    let age = (now - row.sent_at.to_utc()).num_hours().max(0);
    let fallback;
    let agent = match row.recipient_agent_id.and_then(|id| agents.get(&id)) {
        Some(name) => name.as_str(),
        None => {
            fallback = message!(messages, "core-suggestion-default-agent").english();
            fallback.as_str()
        }
    };
    let last = row.recipient_agent_id.and_then(|id| calls.get(&id));
    Ok(Some(last.map_or_else(
        || {
            message!(
                messages,
                "core-suggestion-waiting-no-call",
                hours = Value::Number(age),
                agent = Value::Text(agent.into())
            )
            .english()
        },
        |last| {
            message!(
                messages,
                "core-suggestion-waiting",
                hours = Value::Number(age),
                agent = Value::Text(agent.into()),
                last = Value::Number((now - last.to_utc()).num_hours().max(0))
            )
            .english()
        },
    )))
}

fn suggestion_record(
    state: &LibraryState,
    task: &space_task::Model,
    row: suggestion::Model,
    on: Vec<SuggestionAnchor>,
    (names, relayed_by, waiting, addressed_target): (
        &HashMap<String, String>,
        Option<AgentIdentity>,
        Option<String>,
        Option<SuggestionReceiptTarget>,
    ),
) -> Result<Suggestion, TaskError> {
    let author = PersonRef::builder()
        .id(row.author_person_id)
        .name(
            names
                .get(&row.author_person_id.to_string())
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing suggestion author".into()))?,
        )
        .build();
    let key = format_key(KeyKind::Suggestion, row.number);
    let short = short_link(state.settings(), LinkKind::Suggestion, &row.link_token);
    let receipts = suggestion_receipts(&row, addressed_target);
    Ok(Suggestion {
        id: row.id.to_string(),
        key,
        short_link: short,
        task_id: encode_task_id(task.random_id),
        author,
        relayed_by,
        words: row.words,
        on,
        receipts,
        waiting,
        removed: Vec::new(),
    })
}

fn suggestion_receipts(
    row: &suggestion::Model,
    addressed_target: Option<SuggestionReceiptTarget>,
) -> Vec<SuggestionReceipt> {
    let mut receipts = vec![SuggestionReceipt {
        kind: "sent".into(),
        at: ApiTime(row.sent_at.to_utc()),
        by: None,
        reason: None,
    }];
    if let Some(at) = row.picked_up_at {
        receipts.push(SuggestionReceipt {
            kind: "picked_up".into(),
            at: ApiTime(at.to_utc()),
            by: None,
            reason: None,
        });
    }
    if let Some(at) = row.withdrawn_at {
        receipts.push(SuggestionReceipt {
            kind: "withdrawn".into(),
            at: ApiTime(at.to_utc()),
            by: None,
            reason: None,
        });
    }
    if let Some(at) = row.addressed_at {
        let by = addressed_target.or_else(|| fallback_addressed_target(row));
        receipts.push(SuggestionReceipt {
            kind: "addressed".into(),
            at: ApiTime(at.to_utc()),
            by,
            reason: None,
        });
    }
    if let Some(at) = row.declined_at {
        receipts.push(SuggestionReceipt {
            kind: "declined".into(),
            at: ApiTime(at.to_utc()),
            by: None,
            reason: row.decline_reason.clone(),
        });
    }
    receipts
}

fn fallback_addressed_target(row: &suggestion::Model) -> Option<SuggestionReceiptTarget> {
    row.addressed_by_kind.as_deref().map(|kind| {
        let label = if kind == "checkpoint" {
            message!(messages, "core-suggestion-target-checkpoint").english()
        } else {
            message!(messages, "core-suggestion-target-decision").english()
        };
        SuggestionReceiptTarget {
            kind: kind.to_owned(),
            id: row.addressed_by_id.map(|id| id.to_string()),
            key: None,
            label,
            chapter: None,
        }
    })
}
