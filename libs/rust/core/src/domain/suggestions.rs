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
use super::goals::{
    GoalError, NewRoundReadBack, Pursuit, PursuitTarget, compute_diff, enter_goal_pursuit,
    latest_pursuit, lock_and_authorize_goal, require_goal_state,
};
use super::id::encode_task_id;
use super::key::{ItemRef, KeyKind, format_key, parse_key};
use super::people::people_names;
use super::request_reads::RequestRead;
use super::request_relays::{RelayAct, RelayTarget, relay_gate};
use super::short_links::{LinkKind, reserve_link_token, short_link};
use super::space_access::{READ_ROLES, SpaceAccessError, SpaceRole, check_space};
use super::spaces::space_address;
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::suggestion_anchors::{
    anchor_records, anchor_records_for_goal, anchor_records_for_goals, anchor_records_for_tasks,
    checkpoint_label, decision_label, selected_anchors, visible_anchors,
};
use super::task_access::{TaskAccessError, TaskAction, check_task};
use super::task_input::validate_one_line;
use super::tasks::{TaskError, TaskTarget};
use crate::entity::{
    space, space_goal, space_goal_plan, space_goal_plan_item, space_goal_pursuit,
    space_member_suggestion as suggestion, space_member_suggestion_anchor as anchor, space_task,
};
use crate::operation::{OperationAccess, object_refs};
use crate::repository::{
    AgentActivityRepository, CheckpointRepository, GoalPlanItemRepository, GoalPlanRepository,
    GoalPursuitRepository, GoalRepository, GoalRoundDecisionRepository,
    MemberSuggestionAnchorRepository, MemberSuggestionRepository, SpaceRepository,
    SpaceSlugRepository, TaskRepository, TaskResultDecisionRepository,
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
    /// The checkpoint, result decision, plan revision ID, or round decision key (`D-<n>`) that acted on this suggestion.
    pub by: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct ReadBackSuggestionInput {
    /// One-line restatement of what the suggestion asks for.
    #[serde(rename = "as")]
    pub as_line: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct CorrectSuggestionInput {
    /// At most 2,000 characters, or the server's lower suggestion limit.
    pub words: String,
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
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct Suggestion {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<String>,
    #[builder(default = None)]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub corrects: Option<String>,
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
    Goal(#[from] GoalError),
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
            Self::Goal(error) => match error {
                GoalError::UnitMismatch { .. } => "goal.unit_mismatch",
                GoalError::DeciderNotAllowed(_) => "goal.decider_not_allowed",
                _ => error.problem().map_or("server.internal", |p| p.code.code),
            },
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
            Self::Goal(error) => error.message(),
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

#[derive(Clone, Debug)]
pub(super) struct OutlineSuggestion {
    pub id: Uuid,
    pub sent_at: i64,
    pub picked_up_at: Option<i64>,
    pub recipient_agent_id: Option<Uuid>,
    pub waiting: bool,
    pub item: RequestRead<Suggestion>,
}

#[derive(Clone, Copy)]
pub(super) enum SuggestionOwnerRef<'a> {
    Goal(&'a space_goal::Model),
    Task(&'a space_task::Model),
}

impl SuggestionOwnerRef<'_> {
    fn space_id(self) -> Uuid {
        match self {
            Self::Task(task) => task.space_id,
            Self::Goal(goal) => goal.space_id,
        }
    }

    fn key(self) -> String {
        match self {
            Self::Task(task) => format_key(KeyKind::Task, task.number),
            Self::Goal(goal) => format_key(KeyKind::Goal, goal.number),
        }
    }

    fn segment(self) -> &'static str {
        match self {
            Self::Task(_) => "tasks",
            Self::Goal(_) => "goals",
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
    let anchors = selected_anchors(&records, input.on, false)?;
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
    let mut sent = hydrate_one_task(write.state(), write.transaction(), &task, row).await?;
    sent.removed = removed;
    Ok(sent)
}

pub async fn suggest_goal(
    write: &mut Write<'_>,
    caller: &Caller,
    target: PursuitTarget<'_>,
    input: SuggestTaskInput,
) -> Result<Suggestion, SuggestionError> {
    require_suggestions_surface(write.state())?;
    let (_, goal) = enter_goal_pursuit(write, caller, target, WriteOperation::SuggestGoal).await?;
    require_goal_state(write, &goal).await?;
    let pursuit = active_goal_pursuit(write.transaction(), write.state(), caller, goal.id).await?;
    relay_gate(
        write,
        caller,
        RelayTarget::Goal {
            goal: &goal,
            request: None,
        },
        (false, RelayAct::SuggestGoal),
    )
    .await
    .map_err(goal_relay_error)?;
    let (words, removed) =
        suggestion_words(input.words, write.state().settings().core.texts.suggestion)?;
    let records = anchor_records_for_goal(write.transaction(), &goal).await?;
    let anchors = selected_anchors(&records, input.on, true)?;
    write.charge_suggestion(caller, goal.space_id).await?;
    let row = insert_goal_suggestion(write, caller, (&goal, &pursuit), None, words).await?;
    save_anchors(write, &row, anchors).await?;
    queue_goal_suggestion_arrival(write, &goal, &row);
    write.record(
        WriteOperation::SuggestGoal,
        &caller.tenant_id,
        vec![object_refs("suggestion", row.id, Some(goal.space_id))],
    );
    let mut sent = hydrate_one_goal(write.state(), write.transaction(), &goal, row).await?;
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
    let (row, owner) = open_suggestion_for_write(write, caller, target).await?;
    require_suggestion_author(caller, &row)?;
    let relay_target = match &owner {
        SuggestionOwner::Task(task) => RelayTarget::Suggestion(task, &row),
        SuggestionOwner::Goal(goal) => RelayTarget::GoalSuggestion(goal, &row),
    };
    relay_gate(
        write,
        caller,
        relay_target,
        (false, RelayAct::WithdrawSuggestion),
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
    present_suggestion(write.state(), write.transaction(), caller, &owner, updated).await
}

pub async fn read_back_suggestion(
    write: &mut Write<'_>,
    caller: &Caller,
    target: SuggestionTarget<'_>,
    input: ReadBackSuggestionInput,
) -> Result<RequestRead<Suggestion>, SuggestionError> {
    require_suggestions_surface(write.state())?;
    write
        .begin_operation(caller, WriteOperation::ReadBackSuggestion, target.into())
        .await??;
    let (row, owner) = open_suggestion_for_write(write, caller, target).await?;
    if matches!(owner, SuggestionOwner::Task(_)) {
        return Err(SuggestionError::StateInvalid(message!(
            messages,
            "core-suggestion-state-invalid-task-read-back",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number))
        )));
    }
    require_suggestion_recipient(write.state(), write.transaction(), caller, &owner, &row).await?;
    let (line, removed) = read_back_words(
        input.as_line,
        write.state().settings().core.texts.suggestion,
    )?;
    if !can_read_back_row(&row) {
        return Err(read_back_state_error_for_row(&row));
    }
    let now = stored_time(write.now_millis()?)?;
    let updated = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .read_back(row.tenant_id, row.id, line, now)
        .await?;
    let Some(updated) = updated else {
        return Err(read_back_miss_error(write.transaction(), &row).await);
    };
    write.record(
        WriteOperation::ReadBackSuggestion,
        &caller.tenant_id,
        vec![object_refs(
            "suggestion",
            updated.id,
            Some(updated.space_id),
        )],
    );
    let mut read =
        present_suggestion(write.state(), write.transaction(), caller, &owner, updated).await?;
    if let RequestRead::Full(item) = &mut read {
        item.removed = removed;
    }
    Ok(read)
}

pub async fn correct_suggestion(
    write: &mut Write<'_>,
    caller: &Caller,
    target: SuggestionTarget<'_>,
    input: CorrectSuggestionInput,
) -> Result<Suggestion, SuggestionError> {
    require_suggestions_surface(write.state())?;
    write
        .begin_operation(caller, WriteOperation::CorrectSuggestion, target.into())
        .await??;
    let (initial, _) =
        load_suggestion_for_caller(OperationAccess::Write(write), caller, target).await?;
    lorebay_http::record_write_target(Some(initial.id));
    let Some(goal_id) = initial.goal_id else {
        require_suggestion_author(caller, &initial)?;
        return Err(SuggestionError::StateInvalid(message!(
            messages,
            "core-suggestion-state-invalid-task-correct",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, initial.number))
        )));
    };
    let (_, goal) = lock_and_authorize_goal(
        write,
        caller,
        PursuitTarget {
            path_space: Some(&initial.space_id.to_string()),
            goal_id: &goal_id.to_string(),
        },
        WriteOperation::CorrectSuggestion,
    )
    .await?;
    let row = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_for_update(initial.tenant_id, initial.id)
        .await?
        .ok_or(SuggestionError::NotFound)?;
    require_suggestion_author(caller, &row)?;
    relay_gate(
        write,
        caller,
        RelayTarget::GoalSuggestion(&goal, &row),
        (false, RelayAct::CorrectSuggestion),
    )
    .await
    .map_err(goal_relay_error)?;
    if !can_correct_row(&row) {
        return Err(correct_state_error_for_row(&row));
    }
    require_goal_state(write, &goal).await?;
    record_goal_correction(write, caller, &goal, &row, input.words).await
}

async fn record_goal_correction(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    row: &suggestion::Model,
    words: String,
) -> Result<Suggestion, SuggestionError> {
    let pursuit = active_goal_pursuit(write.transaction(), write.state(), caller, goal.id).await?;
    let (words, removed) = suggestion_words(words, write.state().settings().core.texts.suggestion)?;
    write.charge_suggestion(caller, goal.space_id).await?;
    let reply =
        insert_goal_suggestion(write, caller, (goal, &pursuit), Some(row.id), words).await?;
    queue_goal_suggestion_arrival(write, goal, &reply);
    write.record(
        WriteOperation::CorrectSuggestion,
        &caller.tenant_id,
        vec![object_refs("suggestion", reply.id, Some(goal.space_id))],
    );
    let mut sent = hydrate_one_goal(write.state(), write.transaction(), goal, reply).await?;
    sent.removed = removed;
    Ok(sent)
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
    let (row, owner) = open_suggestion_for_write(write, caller, target).await?;
    require_suggestion_recipient(write.state(), write.transaction(), caller, &owner, &row).await?;
    if !can_answer_row(&row) {
        return Err(state_error_for_row(&row));
    }
    let by = resolve_addressed_by(write.transaction(), &owner, &row, &input.by).await?;
    let now = stored_time(write.now_millis()?)?;
    let updated = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .address((row.tenant_id, row.id), by, caller.agent_id(), now)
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
    present_suggestion(write.state(), write.transaction(), caller, &owner, updated).await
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
    let (row, owner) = open_suggestion_for_write(write, caller, target).await?;
    require_suggestion_recipient(write.state(), write.transaction(), caller, &owner, &row).await?;
    let (reason, removed) =
        decline_reason_words(input.reason, write.state().settings().core.texts.reason)?;
    if !can_answer_row(&row) {
        return Err(state_error_for_row(&row));
    }
    let now = stored_time(write.now_millis()?)?;
    let updated = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .decline((row.tenant_id, row.id), reason, caller.agent_id(), now)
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
        present_suggestion(write.state(), write.transaction(), caller, &owner, updated).await?;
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
            let owner = load_suggestion_owner(handle.transaction(), &row).await?;
            present_suggestion(state, handle.transaction(), caller, &owner, row).await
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

#[derive(Clone, Debug)]
enum SuggestionOwner {
    Goal(Box<space_goal::Model>),
    Task(Box<space_task::Model>),
}

impl SuggestionOwner {
    fn as_ref(&self) -> SuggestionOwnerRef<'_> {
        match self {
            Self::Goal(goal) => SuggestionOwnerRef::Goal(goal),
            Self::Task(task) => SuggestionOwnerRef::Task(task),
        }
    }

    fn key(&self) -> String {
        self.as_ref().key()
    }
}

async fn active_goal_pursuit(
    tx: &DatabaseTransaction,
    state: &LibraryState,
    caller: &Caller,
    goal_id: Uuid,
) -> Result<Pursuit, SuggestionError> {
    latest_pursuit((tx, state), caller, goal_id)
        .await?
        .filter(|pursuit| pursuit.row.ended_at.is_none())
        .ok_or_else(|| {
            GoalError::StateInvalid(message!(messages, "core-suggestion-goal-no-pursuer")).into()
        })
}

fn goal_relay_error(error: super::PersonRequestError) -> SuggestionError {
    match super::task_verdicts::task_relay_error(error) {
        TaskError::Database(err) => SuggestionError::Database(err),
        TaskError::Internal(err) => SuggestionError::Internal(err),
        other => SuggestionError::Task(other),
    }
}

fn queue_goal_suggestion_arrival(
    write: &mut Write<'_>,
    goal: &space_goal::Model,
    row: &suggestion::Model,
) {
    write.queue_arrival(
        goal.tenant_id,
        NewArrival {
            space_id: Some(goal.space_id),
            agent_id: row.recipient_agent_id,
            person_id: None,
            kind: "suggestion",
            request_id: None,
            task_id: None,
            source_id: Some(row.id),
            actor_person_id: Some(row.author_person_id),
            not_yet_reason: None,
            captured_target: None,
            version: None,
            created_at: row.sent_at,
        },
    );
}

async fn load_suggestion_owner(
    tx: &DatabaseTransaction,
    row: &suggestion::Model,
) -> Result<SuggestionOwner, SuggestionError> {
    if let Some(task_id) = row.task_id {
        let task = TaskRepository::builder()
            .connection(tx)
            .build()
            .by_id(&task_id.to_string())
            .await?
            .ok_or(SuggestionError::NotFound)?;
        return Ok(SuggestionOwner::Task(Box::new(task)));
    }
    if let Some(goal_id) = row.goal_id {
        let goal = GoalRepository::builder()
            .connection(tx)
            .build()
            .by_id(&goal_id.to_string())
            .await?
            .ok_or(SuggestionError::NotFound)?;
        return Ok(SuggestionOwner::Goal(Box::new(goal)));
    }
    Err(SuggestionError::NotFound)
}

async fn require_suggestion_recipient(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    owner: &SuggestionOwner,
    row: &suggestion::Model,
) -> Result<(), SuggestionError> {
    let owner_agent = match owner {
        SuggestionOwner::Task(task) => task.holder.or(task.agent_id).or(row.recipient_agent_id),
        SuggestionOwner::Goal(goal) => latest_pursuit((tx, state), caller, goal.id)
            .await?
            .filter(|pursuit| pursuit.row.ended_at.is_none())
            .map(|pursuit| pursuit.row.agent_id),
    };
    if caller.is_agent() && caller.agent_id() == owner_agent {
        return Ok(());
    }
    if caller.is_agent() && matches!(owner, SuggestionOwner::Task(_)) && owner_agent.is_none() {
        return Err(SuggestionError::StateInvalid(message!(
            messages,
            "core-suggestion-state-invalid-unpicked",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number))
        )));
    }
    let suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number));
    if matches!(owner, SuggestionOwner::Goal(_)) && owner_agent.is_none() {
        return Err(SuggestionError::NotRecipient(message!(
            messages,
            "core-suggestion-not-pursuer",
            goal = Value::Text(owner.key()),
            suggestion = suggestion
        )));
    }
    let takeover = owner_agent.is_some() && owner_agent != row.recipient_agent_id;
    let agent = match owner_agent {
        Some(id) => agent_name_for_suggestion(tx, row.space_id, caller, id).await?,
        None => message!(messages, "core-suggestion-default-agent").english(),
    };
    Err(SuggestionError::NotRecipient(not_recipient_detail(
        takeover, owner, row, &agent,
    )))
}

fn not_recipient_detail(
    takeover: bool,
    owner: &SuggestionOwner,
    row: &suggestion::Model,
    agent: &str,
) -> Message {
    let suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number));
    match (takeover, owner) {
        (true, SuggestionOwner::Task(task)) => message!(
            messages,
            "core-suggestion-not-recipient-holder",
            suggestion = suggestion,
            task = Value::Text(format_key(KeyKind::Task, task.number)),
            agent = Value::Text(agent.to_owned())
        ),
        (true, SuggestionOwner::Goal(goal)) => message!(
            messages,
            "core-suggestion-not-recipient-goal",
            suggestion = suggestion,
            goal = Value::Text(format_key(KeyKind::Goal, goal.number)),
            agent = Value::Text(agent.to_owned())
        ),
        (false, _) => message!(
            messages,
            "core-suggestion-not-recipient",
            suggestion = suggestion,
            agent = Value::Text(agent.to_owned())
        ),
    }
}

async fn agent_name_for_suggestion(
    tx: &DatabaseTransaction,
    space_id: Uuid,
    caller: &Caller,
    id: Uuid,
) -> Result<String, DbErr> {
    Ok(agent_names_for_caller(tx, from_ref(&space_id), caller)
        .await?
        .remove(&id)
        .unwrap_or_else(|| message!(messages, "core-suggestion-default-agent").english()))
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
) -> Result<(suggestion::Model, SuggestionOwner), SuggestionError> {
    let (row, role) =
        load_suggestion_for_caller(OperationAccess::Write(write), caller, target).await?;
    lorebay_http::record_write_target_if_unset(Some(row.id));
    open_space(write, row.space_id, SpaceEntry::Target(role)).await?;
    let tx = write.transaction();
    // Lock the owner before authorization so a concurrent takeover cannot displace the caller.
    let owner = if let Some(task_id) = row.task_id {
        SuggestionOwner::Task(Box::new(
            TaskRepository::builder()
                .connection(tx)
                .build()
                .lock_by_id_with(&task_id.to_string(), LockType::NoKeyUpdate)
                .await?
                .ok_or(SuggestionError::NotFound)?,
        ))
    } else if let Some(goal_id) = row.goal_id {
        SuggestionOwner::Goal(Box::new(
            GoalRepository::builder()
                .connection(tx)
                .build()
                .lock_in_space(row.space_id, &goal_id.to_string())
                .await?
                .ok_or(SuggestionError::NotFound)?,
        ))
    } else {
        return Err(SuggestionError::NotFound);
    };
    let row = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .find_by_id(row.tenant_id, row.id)
        .await?
        .ok_or(SuggestionError::NotFound)?;
    Ok((row, owner))
}

const fn can_answer_row(row: &suggestion::Model) -> bool {
    row.picked_up_at.is_some()
        && row.withdrawn_at.is_none()
        && row.addressed_at.is_none()
        && row.declined_at.is_none()
}

const fn can_read_back_row(row: &suggestion::Model) -> bool {
    can_answer_row(row) && row.read_back_at.is_none()
}

const fn can_correct_row(row: &suggestion::Model) -> bool {
    row.goal_id.is_some()
        && row.read_back_at.is_some()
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

fn read_back_state_error_for_row(row: &suggestion::Model) -> SuggestionError {
    if row.withdrawn_at.is_none()
        && row.addressed_at.is_none()
        && row.declined_at.is_none()
        && row.read_back_at.is_some()
    {
        return SuggestionError::StateInvalid(message!(
            messages,
            "core-suggestion-state-invalid-read-back",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number))
        ));
    }
    state_error_for_row(row)
}

fn correct_state_error_for_row(row: &suggestion::Model) -> SuggestionError {
    if row.withdrawn_at.is_none()
        && row.addressed_at.is_none()
        && row.declined_at.is_none()
        && row.read_back_at.is_none()
    {
        return SuggestionError::StateInvalid(message!(
            messages,
            "core-suggestion-state-invalid-not-read-back",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number))
        ));
    }
    state_error_for_row(row)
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

async fn read_back_miss_error(
    tx: &DatabaseTransaction,
    row: &suggestion::Model,
) -> SuggestionError {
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
    read_back_state_error_for_row(&current)
}

type AddressedBy = (&'static str, Option<Uuid>, Option<i64>);

async fn resolve_addressed_by(
    tx: &DatabaseTransaction,
    owner: &SuggestionOwner,
    row: &suggestion::Model,
    raw: &str,
) -> Result<AddressedBy, TaskError> {
    match owner {
        SuggestionOwner::Task(task) => {
            resolve_task_addressed_by(tx, row.tenant_id, task.id, raw).await
        }
        SuggestionOwner::Goal(goal) => resolve_goal_addressed_by(tx, goal.id, raw).await,
    }
}

async fn resolve_task_addressed_by(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    task_id: Uuid,
    raw_id: &str,
) -> Result<AddressedBy, TaskError> {
    let invalid = || TaskError::Validation {
        field: "by",
        code: "invalid",
        detail: message!(messages, "core-suggestion-by-invalid"),
    };
    let id = stored_id(raw_id).ok_or_else(invalid)?;
    if let Some(checkpoint) = CheckpointRepository::builder()
        .connection(tx)
        .build()
        .by_id(&task_id.to_string(), raw_id)
        .await?
        && checkpoint.tenant_id == tenant_id
    {
        return Ok(("checkpoint", Some(checkpoint.id), None));
    }
    if let Some((decision, _)) = TaskResultDecisionRepository::builder()
        .connection(tx)
        .build()
        .for_task_by_id(tenant_id, task_id, id)
        .await?
    {
        return Ok(("decision", Some(decision.id), None));
    }
    Err(invalid())
}

async fn resolve_goal_addressed_by(
    tx: &DatabaseTransaction,
    goal_id: Uuid,
    raw: &str,
) -> Result<AddressedBy, TaskError> {
    let invalid = || TaskError::Validation {
        field: "by",
        code: "invalid",
        detail: message!(messages, "core-suggestion-goal-by-invalid"),
    };
    if let Some(id) = stored_id(raw)
        && let Some(plan) = GoalPlanRepository::builder()
            .connection(tx)
            .build()
            .by_id(id)
            .await?
        && plan.goal_id == goal_id
    {
        return Ok(("plan_revision", Some(plan.id), None));
    }
    if let Some(number) = parse_key(KeyKind::Decision, raw)
        && GoalRoundDecisionRepository::builder()
            .connection(tx)
            .build()
            .for_goal_by_number(goal_id, number)
            .await?
            .is_some()
    {
        return Ok(("decision", None, Some(number)));
    }
    Err(invalid())
}

fn read_back_words(mut line: String, limit: usize) -> Result<(String, Vec<String>), TaskError> {
    let mut sanitizer = crate::TextSanitizer::new();
    sanitizer.clean(&mut line, "as");
    validate_one_line(&line, limit).map_err(|_| TaskError::Validation {
        field: "as",
        code: "invalid",
        detail: message!(
            messages,
            "core-suggestion-read-back-invalid",
            limit = Value::Number(i64::try_from(limit).unwrap_or(i64::MAX))
        ),
    })?;
    Ok((line, sanitizer.into_removals()))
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

pub(super) async fn read_back_goal_suggestions(
    write: &mut Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    items: Vec<NewRoundReadBack>,
    now: DateTimeWithTimeZone,
) -> Result<(), SuggestionError> {
    if items.is_empty() {
        return Ok(());
    }
    let limit = write.state().settings().core.texts.suggestion;
    let mut suggestions = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .for_goal(goal.tenant_id, goal.space_id, goal.id)
        .await?;
    for (idx, item) in items.into_iter().enumerate() {
        let (line, _) = read_back_words(item.as_line, limit).map_err(|err| match err {
            TaskError::Validation { detail, .. } => SuggestionError::Goal(GoalError::Validation {
                field: format!("read_backs.{idx}.as"),
                detail,
            }),
            other => SuggestionError::Task(other),
        })?;
        let reference = ItemRef::parse(KeyKind::Suggestion, &item.suggestion);
        let found = suggestions
            .iter_mut()
            .find(|row| match reference {
                ItemRef::Id(id) => stored_id(id) == Some(row.id),
                ItemRef::Key(number) => row.number == number,
            })
            .ok_or(SuggestionError::NotFound)?;
        if !can_read_back_row(found) {
            return Err(read_back_state_error_for_row(found));
        }
        // Each entry writes its own restatement with a conditional state check.
        let Some(updated) = MemberSuggestionRepository::builder()
            .connection(write.transaction())
            .build()
            .read_back(found.tenant_id, found.id, line, now)
            .await?
        else {
            return Err(read_back_miss_error(write.transaction(), found).await);
        };
        write.record(
            WriteOperation::ReadBackSuggestion,
            &caller.tenant_id,
            vec![object_refs(
                "suggestion",
                updated.id,
                Some(updated.space_id),
            )],
        );
        *found = updated;
    }
    Ok(())
}

pub(super) async fn check_goal_suggestion_addressable(
    tx: &DatabaseTransaction,
    goal: &space_goal::Model,
    suggestion_ref: &str,
) -> Result<suggestion::Model, SuggestionError> {
    let found = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .find_in_space(
            goal.tenant_id,
            goal.space_id,
            ItemRef::parse(KeyKind::Suggestion, suggestion_ref),
        )
        .await?
        .filter(|row| row.goal_id == Some(goal.id))
        .ok_or(SuggestionError::NotFound)?;
    if !can_answer_row(&found) {
        return Err(state_error_for_row(&found));
    }
    Ok(found)
}

pub(super) async fn address_goal_suggestion_in_plan(
    write: &mut Write<'_>,
    caller: &Caller,
    plan_id: Uuid,
    found: &suggestion::Model,
    now: DateTimeWithTimeZone,
) -> Result<(), SuggestionError> {
    let Some(updated) = MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .address(
            (found.tenant_id, found.id),
            ("plan_revision", Some(plan_id), None),
            caller.agent_id(),
            now,
        )
        .await?
    else {
        return Err(answer_miss_error(write.transaction(), found).await);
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
    Ok(())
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
        let address = shared_suggestion_address(
            (state, tx),
            caller,
            (
                task.space_id,
                "tasks",
                &format_key(KeyKind::Task, task.number),
            ),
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

pub(super) async fn next_unread_back_suggestion(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    goal: &space_goal::Model,
) -> Result<Option<String>, GoalError> {
    if !state.settings().released.contains(SUGGESTIONS_SURFACE)
        || caller.agent_id().is_none()
        || goal.state != "active"
    {
        return Ok(None);
    }
    let pursuit = GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .latest_for(&[goal.id])
        .await?
        .pop();
    let Some(pursuit) =
        pursuit.filter(|row| row.ended_at.is_none() && Some(row.agent_id) == caller.agent_id())
    else {
        return Ok(None);
    };
    let Some(row) = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .oldest_unread_back_for_pursuit((goal.tenant_id, goal.space_id, goal.id), pursuit.id)
        .await?
    else {
        return Ok(None);
    };
    if is_shared_channel(state, tx, caller)
        .await
        .map_err(anyhow::Error::from)?
    {
        let address = shared_suggestion_address(
            (state, tx),
            caller,
            (
                goal.space_id,
                "goals",
                &format_key(KeyKind::Goal, goal.number),
            ),
        )
        .await
        .map_err(anyhow::Error::from)?;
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
            "core-suggestion-next-step-read-back",
            suggestion = Value::Text(format_key(KeyKind::Suggestion, row.number)),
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
    suggestion_address_for_slug((state, tx), caller, (space_slug, "tasks", task_key)).await
}

pub(super) async fn suggestion_address_for_slug(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    (space_slug, segment, key): (&str, &str, &str),
) -> Result<String, TaskError> {
    let words = waiting_words_input(state.settings(), tx, caller, "")
        .await
        .map_err(anyhow::Error::from)?;
    Ok(format!(
        "{}/{segment}/{key}",
        space_address(&words.host, &words.namespace, space_slug),
    ))
}

async fn shared_suggestion_address(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    (space_id, segment, key): (Uuid, &str, &str),
) -> Result<String, TaskError> {
    let space = SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current(&space_id.to_string())
        .await?
        .ok_or(TaskError::Access(TaskAccessError::NotFound))?;
    suggestion_address_for_slug((state, tx), caller, (&space.slug, segment, key)).await
}

async fn present_suggestion(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    owner: &SuggestionOwner,
    row: suggestion::Model,
) -> Result<RequestRead<Suggestion>, SuggestionError> {
    if is_shared_channel(state, tx, caller).await? {
        let pursuits = match owner {
            SuggestionOwner::Goal(_) => load_suggestion_pursuits(tx, from_ref(&row)).await?,
            SuggestionOwner::Task(_) => HashMap::new(),
        };
        let waiting = is_waiting_suggestion(owner.as_ref(), &row, &pursuits);
        let owner_ref = owner.as_ref();
        let address = shared_suggestion_address(
            (state, tx),
            caller,
            (owner_ref.space_id(), owner_ref.segment(), &owner_ref.key()),
        )
        .await?;
        return Ok(RequestRead::Waiting {
            say: generic_suggestion_notice(&address, waiting),
            address,
        });
    }
    Ok(RequestRead::Full(match owner {
        SuggestionOwner::Task(task) => hydrate_one_task(state, tx, task, row).await?,
        SuggestionOwner::Goal(goal) => hydrate_one_goal(state, tx, goal, row).await?,
    }))
}

async fn hydrate_one_task(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    task: &space_task::Model,
    row: suggestion::Model,
) -> Result<Suggestion, SuggestionError> {
    let mut hydrated = hydrate_suggestions(state, tx, (from_ref(&task), &[]), vec![row]).await?;
    hydrated
        .pop()
        .ok_or_else(|| SuggestionError::Database(DbErr::Type("Missing suggestion".into())))
}

async fn hydrate_one_goal(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    goal: &space_goal::Model,
    row: suggestion::Model,
) -> Result<Suggestion, SuggestionError> {
    let mut hydrated = hydrate_suggestions(state, tx, (&[], from_ref(&goal)), vec![row]).await?;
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
        task_id: Set(Some(task.id)),
        goal_id: Set(None),
        author_person_id: Set(require_stored_id(caller.person_id())?),
        relayed_by_agent_id: Set(caller.agent_id()),
        recipient_agent_id: Set(task.holder.or(task.agent_id)),
        recipient_pursuit_id: Set(None),
        words: Set(words),
        created_at: Set(at),
        updated_at: Set(at),
        sent_at: Set(at),
        picked_up_at: Set(None),
        withdrawn_at: Set(None),
        read_back_at: Set(None),
        read_back_line: Set(None),
        corrects_id: Set(None),
        addressed_at: Set(None),
        answering_agent_id: Set(None),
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

async fn insert_goal_suggestion(
    write: &Write<'_>,
    caller: &Caller,
    (goal, pursuit): (&space_goal::Model, &Pursuit),
    corrects_id: Option<Uuid>,
    words: String,
) -> Result<suggestion::Model, SuggestionError> {
    let tx = write.transaction();
    let at = stored_time(write.now_millis()?)?;
    let number = SpaceRepository::builder()
        .connection(tx)
        .build()
        .take_number(
            &goal.space_id.to_string(),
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
        tenant_id: Set(goal.tenant_id),
        space_id: Set(goal.space_id),
        number: Set(number),
        link_token: Set(token),
        task_id: Set(None),
        goal_id: Set(Some(goal.id)),
        author_person_id: Set(require_stored_id(caller.person_id())?),
        relayed_by_agent_id: Set(caller.agent_id()),
        recipient_agent_id: Set(Some(pursuit.row.agent_id)),
        recipient_pursuit_id: Set(Some(pursuit.row.id)),
        words: Set(words),
        created_at: Set(at),
        updated_at: Set(at),
        sent_at: Set(at),
        picked_up_at: Set(None),
        withdrawn_at: Set(None),
        read_back_at: Set(None),
        read_back_line: Set(None),
        corrects_id: Set(corrects_id),
        addressed_at: Set(None),
        answering_agent_id: Set(None),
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
    use super::suggestion_anchors::AnchorTarget;
    use crate::entity::space_member_suggestion_anchor::ActiveModel;
    if anchors.is_empty() {
        return Ok(());
    }
    let rows = anchors
        .into_iter()
        .enumerate()
        .map(|(position, anchor)| {
            let (record_id, record_number) = match anchor.target {
                AnchorTarget::Uuid(id) => (Some(id), None),
                AnchorTarget::Number(num) => (None, Some(num)),
            };
            Ok(ActiveModel {
                tenant_id: Set(row.tenant_id),
                space_id: Set(row.space_id),
                suggestion_id: Set(row.id),
                position: Set(
                    i64::try_from(position).map_err(|error| DbErr::Type(error.to_string()))?
                ),
                key_kind: Set(anchor.kind.into()),
                record_id: Set(record_id),
                record_number: Set(record_number),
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

pub(super) async fn outline_suggestions(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    owner: SuggestionOwnerRef<'_>,
    rows: Vec<suggestion::Model>,
) -> Result<Vec<OutlineSuggestion>, TaskError> {
    if !state.settings().released.contains(SUGGESTIONS_SURFACE) || rows.is_empty() {
        return Ok(Vec::new());
    }
    let pursuits = match owner {
        SuggestionOwnerRef::Goal(_) => load_suggestion_pursuits(tx, &rows).await?,
        SuggestionOwnerRef::Task(_) => HashMap::new(),
    };
    let meta: Vec<OutlineSuggestionMeta> = rows
        .iter()
        .map(|row| {
            (
                row.id,
                wire_time(row.sent_at),
                row.picked_up_at.map(wire_time),
                row.recipient_agent_id,
                is_waiting_suggestion(owner, row, &pursuits),
            )
        })
        .collect();
    if is_shared_channel(state, tx, caller).await? {
        return shared_outline_suggestions((state, tx), caller, owner, meta).await;
    }
    let hydrated = match owner {
        SuggestionOwnerRef::Task(task) => {
            hydrate_suggestions(state, tx, (from_ref(&task), &[]), rows).await?
        }
        SuggestionOwnerRef::Goal(goal) => {
            hydrate_suggestions(state, tx, (&[], from_ref(&goal)), rows).await?
        }
    };
    let mut by_id: HashMap<Uuid, Suggestion> = hydrated
        .into_iter()
        .filter_map(|item| stored_id(&item.id).map(|id| (id, item)))
        .collect();
    Ok(meta
        .into_iter()
        .filter_map(|(id, sent_at, picked_up_at, recipient_agent_id, waiting)| {
            by_id.remove(&id).map(|item| OutlineSuggestion {
                id,
                sent_at,
                picked_up_at,
                recipient_agent_id,
                waiting,
                item: RequestRead::Full(item),
            })
        })
        .collect())
}

type OutlineSuggestionMeta = (Uuid, i64, Option<i64>, Option<Uuid>, bool);

async fn shared_outline_suggestions(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    owner: SuggestionOwnerRef<'_>,
    meta: Vec<OutlineSuggestionMeta>,
) -> Result<Vec<OutlineSuggestion>, TaskError> {
    let address = shared_suggestion_address(
        (state, tx),
        caller,
        (owner.space_id(), owner.segment(), &owner.key()),
    )
    .await?;
    Ok(meta
        .into_iter()
        .map(
            |(id, sent_at, picked_up_at, recipient_agent_id, waiting)| OutlineSuggestion {
                id,
                sent_at,
                picked_up_at,
                recipient_agent_id,
                waiting,
                item: RequestRead::Waiting {
                    say: generic_suggestion_notice(&address, waiting),
                    address: address.clone(),
                },
            },
        )
        .collect())
}

pub(super) async fn suggestions_for_task(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    task: &space_task::Model,
) -> Result<Vec<Suggestion>, TaskError> {
    let rows = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .for_task(task.tenant_id, task.space_id, task.id)
        .await?;
    hydrate_suggestions(state, tx, (from_ref(&task), &[]), rows).await
}

pub(super) async fn suggestions_for_goal(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    goal: &space_goal::Model,
    space_slug: &str,
) -> Result<Vec<RequestRead<Suggestion>>, GoalError> {
    let rows = MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .for_goal(goal.tenant_id, goal.space_id, goal.id)
        .await?;
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    if is_shared_channel(state, tx, caller)
        .await
        .map_err(|e| match e {
            TaskError::Caller(err) => GoalError::Caller(err),
            TaskError::Database(err) => GoalError::Database(err),
            TaskError::Internal(err) => GoalError::Internal(err),
            other => GoalError::Internal(anyhow::Error::from(other)),
        })?
    {
        return shared_goal_suggestion_reads((state, tx), caller, (goal, space_slug), rows).await;
    }
    let hydrated = hydrate_suggestions(state, tx, (&[], from_ref(&goal)), rows)
        .await
        .map_err(|e| match e {
            TaskError::Database(err) => GoalError::Database(err),
            TaskError::Internal(err) => GoalError::Internal(err),
            other => GoalError::Internal(anyhow::Error::from(other)),
        })?;
    Ok(hydrated.into_iter().map(RequestRead::Full).collect())
}

async fn shared_goal_suggestion_reads(
    (state, tx): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    (goal, space_slug): (&space_goal::Model, &str),
    rows: Vec<suggestion::Model>,
) -> Result<Vec<RequestRead<Suggestion>>, GoalError> {
    let pursuits = load_suggestion_pursuits(tx, &rows).await?;
    let address = suggestion_address_for_slug(
        (state, tx),
        caller,
        (space_slug, "goals", &format_key(KeyKind::Goal, goal.number)),
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(rows
        .into_iter()
        .map(|row| {
            let waiting = is_waiting_suggestion(SuggestionOwnerRef::Goal(goal), &row, &pursuits);
            RequestRead::Waiting {
                say: generic_suggestion_notice(&address, waiting),
                address: address.clone(),
            }
        })
        .collect())
}

fn is_waiting_suggestion(
    owner: SuggestionOwnerRef<'_>,
    row: &suggestion::Model,
    pursuits: &HashMap<Uuid, space_goal_pursuit::Model>,
) -> bool {
    if row.withdrawn_at.is_some() || row.addressed_at.is_some() || row.declined_at.is_some() {
        return false;
    }
    match owner {
        SuggestionOwnerRef::Task(task) => matches!(task.state.as_str(), "working" | "waiting"),
        SuggestionOwnerRef::Goal(goal) => {
            goal.state == "active"
                && row
                    .recipient_pursuit_id
                    .and_then(|id| pursuits.get(&id))
                    .is_some_and(|pursuit| pursuit.ended_at.is_none())
        }
    }
}

pub(super) async fn hydrate_suggestions(
    state: &LibraryState,
    tx: &impl ConnectionTrait,
    (tasks, goals): (&[&space_task::Model], &[&space_goal::Model]),
    rows: Vec<suggestion::Model>,
) -> Result<Vec<Suggestion>, TaskError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let task_map: HashMap<Uuid, &space_task::Model> =
        tasks.iter().map(|task| (task.id, *task)).collect();
    let goal_map: HashMap<Uuid, &space_goal::Model> =
        goals.iter().map(|goal| (goal.id, *goal)).collect();
    let tenant_id = rows[0].tenant_id;
    let (anchors, records_by_task, records_by_goal) =
        load_suggestion_anchors(tx, tenant_id, (&task_map, &goal_map), &rows).await?;
    let (names, agents, last_calls) = load_suggestion_actors(tx, tenant_id, &rows).await?;
    let pursuits = load_suggestion_pursuits(tx, &rows).await?;
    let corrects_keys = load_corrects_keys(tx, &rows).await?;
    let (addressed_by_id, addressed_by_number) =
        load_addressed_targets(tx, tenant_id, &rows).await?;
    rows.into_iter()
        .filter_map(|row| {
            let owner = suggestion_owner_ref(&row, &task_map, &goal_map)?;
            let records = owner_anchor_records(owner, &records_by_task, &records_by_goal);
            let on = visible_anchors(
                records,
                anchors
                    .iter()
                    .filter(|anchor| anchor.suggestion_id == row.id),
            );
            let waiting = match waiting_words(state, owner, &row, (&last_calls, &agents, &pursuits))
            {
                Ok(waiting) => waiting,
                Err(error) => return Some(Err(error)),
            };
            let addressed_target =
                addressed_target_for_row(&row, &addressed_by_id, &addressed_by_number);
            let answering_agent_name = row
                .answering_agent_id
                .and_then(|id| agents.get(&id).cloned())
                .unwrap_or_else(|| message!(messages, "core-suggestion-default-agent").english());
            let relayed_by = suggestion_relay(&row, &agents);
            let corrects = row
                .corrects_id
                .and_then(|id| corrects_keys.get(&id))
                .cloned();
            Some(suggestion_record(
                state,
                owner,
                row,
                on,
                (
                    &names,
                    relayed_by,
                    waiting,
                    addressed_target,
                    &answering_agent_name,
                    corrects,
                ),
            ))
        })
        .collect()
}

fn suggestion_relay(
    row: &suggestion::Model,
    agents: &HashMap<Uuid, String>,
) -> Option<AgentIdentity> {
    row.relayed_by_agent_id.map(|id| AgentIdentity {
        id: id.to_string(),
        name: agents.get(&id).cloned().unwrap_or_else(|| id.to_string()),
    })
}

async fn load_corrects_keys(
    tx: &impl ConnectionTrait,
    rows: &[suggestion::Model],
) -> Result<HashMap<Uuid, String>, DbErr> {
    let mut keys: HashMap<Uuid, String> = rows
        .iter()
        .map(|r| (r.id, format_key(KeyKind::Suggestion, r.number)))
        .collect();
    let missing: Vec<Uuid> = rows
        .iter()
        .filter_map(|r| r.corrects_id)
        .filter(|id| !keys.contains_key(id))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    for row in MemberSuggestionRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&missing)
        .await?
    {
        keys.insert(row.id, format_key(KeyKind::Suggestion, row.number));
    }
    Ok(keys)
}

fn addressed_target_for_row(
    row: &suggestion::Model,
    addressed_by_id: &HashMap<Uuid, SuggestionReceiptTarget>,
    addressed_by_number: &HashMap<i64, SuggestionReceiptTarget>,
) -> Option<SuggestionReceiptTarget> {
    row.addressed_by_id
        .and_then(|id| addressed_by_id.get(&id).cloned())
        .or_else(|| {
            row.addressed_by_number
                .and_then(|num| addressed_by_number.get(&num).cloned())
        })
}

fn owner_anchor_records<'a>(
    owner: SuggestionOwnerRef<'_>,
    records_by_task: &'a HashMap<Uuid, Vec<super::suggestion_anchors::AnchorRecord>>,
    records_by_goal: &'a HashMap<Uuid, Vec<super::suggestion_anchors::AnchorRecord>>,
) -> &'a [super::suggestion_anchors::AnchorRecord] {
    match owner {
        SuggestionOwnerRef::Task(task) => {
            records_by_task.get(&task.id).map_or(&[][..], Vec::as_slice)
        }
        SuggestionOwnerRef::Goal(goal) => {
            records_by_goal.get(&goal.id).map_or(&[][..], Vec::as_slice)
        }
    }
}

fn suggestion_owner_ref<'a>(
    row: &suggestion::Model,
    task_map: &HashMap<Uuid, &'a space_task::Model>,
    goal_map: &HashMap<Uuid, &'a space_goal::Model>,
) -> Option<SuggestionOwnerRef<'a>> {
    if let Some(task_id) = row.task_id {
        task_map
            .get(&task_id)
            .copied()
            .map(SuggestionOwnerRef::Task)
    } else if let Some(goal_id) = row.goal_id {
        goal_map
            .get(&goal_id)
            .copied()
            .map(SuggestionOwnerRef::Goal)
    } else {
        None
    }
}

async fn load_suggestion_pursuits(
    tx: &impl ConnectionTrait,
    rows: &[suggestion::Model],
) -> Result<HashMap<Uuid, space_goal_pursuit::Model>, DbErr> {
    let pursuit_ids: Vec<Uuid> = rows
        .iter()
        .filter_map(|row| row.recipient_pursuit_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if pursuit_ids.is_empty() {
        return Ok(HashMap::new());
    }
    Ok(GoalPursuitRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&pursuit_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect())
}

type LoadedAddressedTargets = (
    HashMap<Uuid, SuggestionReceiptTarget>,
    HashMap<i64, SuggestionReceiptTarget>,
);

async fn load_addressed_targets(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    rows: &[suggestion::Model],
) -> Result<LoadedAddressedTargets, DbErr> {
    let checkpoint_ids = addressed_ids(rows, "checkpoint");
    let decision_ids = addressed_ids(rows, "decision");
    let plan_ids = addressed_ids(rows, "plan_revision");
    let mut by_id = HashMap::new();
    for cp in CheckpointRepository::builder()
        .connection(tx)
        .build()
        .by_ids(tenant_id, &checkpoint_ids)
        .await?
    {
        by_id.insert(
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
        by_id.insert(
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
    load_plan_revision_targets(tx, tenant_id, &plan_ids, &mut by_id).await?;
    let by_number = rows
        .iter()
        .filter(|row| row.addressed_by_kind.as_deref() == Some("decision"))
        .filter_map(|row| row.addressed_by_number)
        .map(|number| {
            let key = format_key(KeyKind::Decision, number);
            (
                number,
                SuggestionReceiptTarget {
                    kind: "decision".into(),
                    id: None,
                    key: Some(key.clone()),
                    label: key,
                    chapter: None,
                },
            )
        })
        .collect();
    Ok((by_id, by_number))
}

fn addressed_ids(rows: &[suggestion::Model], kind: &str) -> Vec<Uuid> {
    rows.iter()
        .filter(|row| row.addressed_by_kind.as_deref() == Some(kind))
        .filter_map(|row| row.addressed_by_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

async fn load_plan_revision_targets(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    plan_ids: &[Uuid],
    targets: &mut HashMap<Uuid, SuggestionReceiptTarget>,
) -> Result<(), DbErr> {
    if plan_ids.is_empty() {
        return Ok(());
    }
    let plans = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .by_ids(plan_ids)
        .await?;
    let goal_ids: Vec<Uuid> = plans.iter().map(|p| p.goal_id).collect();
    let all_plans = GoalPlanRepository::builder()
        .connection(tx)
        .build()
        .for_goals(tenant_id, &goal_ids)
        .await?;
    let all_plan_ids: Vec<Uuid> = all_plans.iter().map(|p| p.id).collect();
    let all_items = GoalPlanItemRepository::builder()
        .connection(tx)
        .build()
        .for_plans(tenant_id, &all_plan_ids)
        .await?;
    let mut items_by_plan: HashMap<Uuid, Vec<space_goal_plan_item::Model>> = HashMap::new();
    for item in all_items {
        items_by_plan.entry(item.plan_id).or_default().push(item);
    }
    let plan_by_num: HashMap<(Uuid, i64), &space_goal_plan::Model> = all_plans
        .iter()
        .map(|p| ((p.goal_id, p.number), p))
        .collect();
    for plan in plans {
        let base_items = if plan.base > 0 {
            plan_by_num
                .get(&(plan.goal_id, plan.base))
                .and_then(|base| items_by_plan.get(&base.id))
                .map_or(&[][..], Vec::as_slice)
        } else {
            &[]
        };
        let current_items = items_by_plan.get(&plan.id).map_or(&[][..], Vec::as_slice);
        let diff = compute_diff((plan.base, base_items), current_items);
        let label = message!(
            messages,
            "core-suggestion-target-plan",
            diff = Value::Text(diff.words)
        )
        .english();
        targets.insert(
            plan.id,
            SuggestionReceiptTarget {
                kind: "plan_revision".into(),
                id: Some(plan.id.to_string()),
                key: None,
                label,
                chapter: None,
            },
        );
    }
    Ok(())
}

type LoadedSuggestionActors = (
    HashMap<String, String>,
    HashMap<Uuid, String>,
    HashMap<Uuid, DateTimeWithTimeZone>,
);

async fn load_suggestion_actors(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    rows: &[suggestion::Model],
) -> Result<LoadedSuggestionActors, DbErr> {
    let authors: Vec<_> = rows
        .iter()
        .map(|row| row.author_person_id.to_string())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let names = people_names(tx, &tenant_id.to_string(), &authors).await?;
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
    HashMap<Uuid, Vec<super::suggestion_anchors::AnchorRecord>>,
);

async fn load_suggestion_anchors(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    (task_map, goal_map): (
        &HashMap<Uuid, &space_task::Model>,
        &HashMap<Uuid, &space_goal::Model>,
    ),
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
        .filter_map(|row| row.task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| task_map.get(&id).copied())
        .collect();
    let anchored_goals: Vec<_> = rows
        .iter()
        .filter(|row| anchored_ids.contains(&row.id))
        .filter_map(|row| row.goal_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|id| goal_map.get(&id).copied())
        .collect();
    let records_by_task = if anchored_tasks.is_empty() {
        HashMap::new()
    } else {
        anchor_records_for_tasks(tx, tenant_id, &anchored_tasks).await?
    };
    let records_by_goal = if anchored_goals.is_empty() {
        HashMap::new()
    } else {
        anchor_records_for_goals(tx, tenant_id, &anchored_goals).await?
    };
    Ok((anchors, records_by_task, records_by_goal))
}

type WaitingContext<'a> = (
    &'a HashMap<Uuid, DateTimeWithTimeZone>,
    &'a HashMap<Uuid, String>,
    &'a HashMap<Uuid, space_goal_pursuit::Model>,
);

type SuggestionRecordDetails<'a> = (
    &'a HashMap<String, String>,
    Option<AgentIdentity>,
    Option<String>,
    Option<SuggestionReceiptTarget>,
    &'a str,
    Option<String>,
);

fn waiting_words(
    state: &LibraryState,
    owner: SuggestionOwnerRef<'_>,
    row: &suggestion::Model,
    (calls, agents, pursuits): WaitingContext<'_>,
) -> Result<Option<String>, TaskError> {
    if row.picked_up_at.is_some() || row.withdrawn_at.is_some() {
        return Ok(None);
    }
    let fallback;
    let agent = match row.recipient_agent_id.and_then(|id| agents.get(&id)) {
        Some(name) => name.as_str(),
        None => {
            fallback = message!(messages, "core-suggestion-default-agent").english();
            fallback.as_str()
        }
    };
    if let Some(ended) = ended_waiting_words(owner, row, pursuits, agent) {
        return Ok(Some(ended));
    }
    let now = stored_time(state.now_millis()?)?.to_utc();
    let age = (now - row.sent_at.to_utc()).num_hours().max(0);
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

fn ended_waiting_words(
    owner: SuggestionOwnerRef<'_>,
    row: &suggestion::Model,
    pursuits: &HashMap<Uuid, space_goal_pursuit::Model>,
    agent: &str,
) -> Option<String> {
    match owner {
        SuggestionOwnerRef::Task(task) if !matches!(task.state.as_str(), "working" | "waiting") => {
            Some(
                message!(
                    messages,
                    "core-suggestion-ended",
                    task = Value::Text(format_key(KeyKind::Task, task.number))
                )
                .english(),
            )
        }
        SuggestionOwnerRef::Goal(goal)
            if goal.state != "active"
                || row
                    .recipient_pursuit_id
                    .and_then(|id| pursuits.get(&id))
                    .is_none_or(|p| p.ended_at.is_some()) =>
        {
            Some(
                message!(
                    messages,
                    "core-suggestion-goal-ended",
                    agent = Value::Text(agent.into()),
                    goal = Value::Text(format_key(KeyKind::Goal, goal.number))
                )
                .english(),
            )
        }
        _ => None,
    }
}

fn suggestion_record(
    state: &LibraryState,
    owner: SuggestionOwnerRef<'_>,
    row: suggestion::Model,
    on: Vec<SuggestionAnchor>,
    (names, relayed_by, waiting, addressed_target, answering_agent_name, corrects): SuggestionRecordDetails<'_>,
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
    let receipts = suggestion_receipts(&row, addressed_target, answering_agent_name);
    let (task_id, goal_id) = match owner {
        SuggestionOwnerRef::Task(task) => (Some(encode_task_id(task.random_id)), None),
        SuggestionOwnerRef::Goal(goal) => (None, Some(goal.id.to_string())),
    };
    Ok(Suggestion {
        id: row.id.to_string(),
        key,
        short_link: short,
        task_id,
        goal_id,
        corrects,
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
    answering_agent_name: &str,
) -> Vec<SuggestionReceipt> {
    let mut receipts = vec![simple_receipt("sent", row.sent_at, None)];
    if let Some(at) = row.picked_up_at {
        receipts.push(simple_receipt("picked_up", at, None));
    }
    if let Some(at) = row.read_back_at {
        receipts.push(simple_receipt("read_back", at, row.read_back_line.clone()));
    }
    if let Some(at) = row.withdrawn_at {
        receipts.push(simple_receipt("withdrawn", at, None));
    }
    if let Some(at) = row.addressed_at {
        let by = addressed_target.or_else(|| fallback_addressed_target(row));
        let note = (row.goal_id.is_some() && row.read_back_at.is_none()).then(|| {
            message!(
                messages,
                "core-suggestion-no-read-back",
                agent = Value::Text(answering_agent_name.to_owned())
            )
            .english()
        });
        receipts.push(SuggestionReceipt {
            kind: "addressed".into(),
            at: ApiTime(at.to_utc()),
            by,
            reason: None,
            line: None,
            note,
        });
    }
    if let Some(at) = row.declined_at {
        receipts.push(SuggestionReceipt {
            kind: "declined".into(),
            at: ApiTime(at.to_utc()),
            by: None,
            reason: row.decline_reason.clone(),
            line: None,
            note: None,
        });
    }
    receipts
}

fn simple_receipt(kind: &str, at: DateTimeWithTimeZone, line: Option<String>) -> SuggestionReceipt {
    SuggestionReceipt {
        kind: kind.into(),
        at: ApiTime(at.to_utc()),
        by: None,
        reason: None,
        line,
        note: None,
    }
}

fn fallback_addressed_target(row: &suggestion::Model) -> Option<SuggestionReceiptTarget> {
    row.addressed_by_kind.as_deref().map(|kind| {
        if kind == "decision"
            && let Some(number) = row.addressed_by_number
        {
            let key = format_key(KeyKind::Decision, number);
            return SuggestionReceiptTarget {
                kind: kind.to_owned(),
                id: None,
                key: Some(key.clone()),
                label: key,
                chapter: None,
            };
        }
        let label = match kind {
            "checkpoint" => message!(messages, "core-suggestion-target-checkpoint").english(),
            "plan_revision" => message!(messages, "core-suggestion-target-plan-revision").english(),
            _ => message!(messages, "core-suggestion-target-decision").english(),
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
