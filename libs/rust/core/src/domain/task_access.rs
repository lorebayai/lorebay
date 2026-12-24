use std::slice::from_ref;

use lorebay_messages::{Message, message};
use sea_orm::{DatabaseTransaction, DbErr, sea_query::LockType};
use thiserror::Error;
use uuid::Uuid;

use super::key::{ItemRef, KeyKind, format_key};
use super::live::readable_live_tasks;
use super::people::people_names;
use super::space_access::{
    SpaceAccessError, SpaceRole, role_in_space, share_agent_membership, tenant_space,
};
use crate::domain::stored::stored_id;
use crate::entity::space;
use crate::entity::space_goal;
use crate::entity::space_task::Model;
use crate::operation::OperationAccess;
use crate::repository::{GoalRepository, PersonRequestRepository, SpaceRepository, TaskRepository};
use crate::{Caller, LibraryState, OperationHandle, SpaceEntry, messages, open_space};

const HELD_ADVICE: &str = "Tell your person. To help, start a task of your own for your part.";

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TaskAccessError {
    #[error("{0}")]
    Canceled(String),
    #[error("{0}")]
    ClaimLapsed(String),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("{0}")]
    Failed(String),
    #[error("{0}")]
    Held(String),
    #[error("{0}")]
    HeldByAnotherParty(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{0}. {advice}", advice = HELD_ADVICE)]
    NotHolder(String),
    #[error("{}", self.message().english())]
    PermissionRequired,
    #[error(transparent)]
    Space(#[from] SpaceAccessError),
    #[error("Operation is not allowed while the task is {0}; {hint}", hint = invalid_state_hint(.0))]
    StateInvalid(String),
    #[error("Operation is not allowed while the task is {state}; {hint}")]
    StateOperationInvalid { state: String, hint: &'static str },
    #[error(
        "Operation is not allowed while the task is waiting on {requests}; it resumes when they are answered or withdrawn"
    )]
    Waiting { requests: String },
}

impl TaskAccessError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Held(_) | Self::HeldByAnotherParty(_) => "task.held",
            Self::NotHolder(_) => "task.not_holder",
            Self::ClaimLapsed(_) => "task.claim_lapsed",
            Self::Canceled(_) => "task.canceled",
            Self::Failed(_) => "task.failed",
            Self::StateInvalid(_) | Self::StateOperationInvalid { .. } | Self::Waiting { .. } => {
                "task.state_invalid"
            }
            Self::NotFound => "task.not_found",
            Self::PermissionRequired => "access.role_not_allowed",
            Self::Space(error) => error.code(),
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::NotFound => message!(messages, "task-not-found"),
            Self::PermissionRequired => message!(messages, "core-access-role-not-allowed"),
            Self::Space(error) => error.message(),
            Self::Canceled(_)
            | Self::ClaimLapsed(_)
            | Self::Failed(_)
            | Self::Held(_)
            | Self::HeldByAnotherParty(_)
            | Self::NotHolder(_)
            | Self::StateInvalid(_)
            | Self::StateOperationInvalid { .. }
            | Self::Waiting { .. } => self.to_string().into(),
        }
    }

    pub(super) fn invalid_state(state: impl Into<String>, hint: &'static str) -> Self {
        let state = state.into();
        if hint == invalid_state_hint(&state) {
            Self::StateInvalid(state)
        } else {
            Self::StateOperationInvalid { state, hint }
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum TaskAction {
    Accept,
    AppendCheckpoint,
    Cancel,
    Change,
    Claim,
    CompleteAgentFile,
    Decline,
    Delete,
    DeleteAgentFile,
    PlanChild,
    RegisterAgentFile,
    Return,
    Review,
    SubmitPersonRequest,
    Verify,
}

#[derive(Clone, Copy, Debug, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TaskCheck<'a> {
    pub task_id: &'a str,
    pub path_space: Option<&'a str>,
    pub action: TaskAction,
}

pub(super) async fn check_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<Model, TaskAccessError> {
    Ok(checked_task(access, caller, check, None).await?.0)
}

/// Also locks `also_lock`, a planned child's blockers, when the action is `PlanChild`.
pub(super) async fn check_task_with_goal(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
    also_lock: &[Uuid],
) -> Result<(Model, Option<space_goal::Model>), TaskAccessError> {
    let (task, goal, _) = checked_task(access, caller, check, Some(also_lock)).await?;
    Ok((task, goal))
}

/// Locks open descendants together with the root in ascending ID order for `TaskAction::Cancel`.
pub(super) async fn check_cancel_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<(Model, Vec<Model>), TaskAccessError> {
    let (task, _, descendants) = checked_task(access, caller, check, None).await?;
    Ok((task, descendants))
}

async fn checked_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
    planned_child: Option<&[Uuid]>,
) -> Result<(Model, Option<space_goal::Model>, Vec<Model>), TaskAccessError> {
    let (task, role, goal, descendants) =
        check_task_party_with_goal(access, caller, check, planned_child).await?;
    if let OperationAccess::Write(write) = access {
        open_space(write, task.space_id, SpaceEntry::Target(role)).await?;
        if ended_refuses(&task, check.action) {
            let otherwise = unread_refusal(&task, caller, check.action);
            let at = (write.state(), write.handle(), caller);
            return Err(ended_refusal(at, &task, otherwise).await?);
        }
    }
    if let Err(error) = check_task_state(&task, caller, check.action) {
        return Err(display_error(access.handle().transaction(), caller, &task, error).await?);
    }
    Ok((task, goal, descendants))
}

pub(super) async fn check_task_party(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<(Model, SpaceRole), TaskAccessError> {
    let (task, role, _, _) = check_task_party_with_goal(access, caller, check, None).await?;
    Ok((task, role))
}

async fn check_task_party_with_goal(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
    planned_child: Option<&[Uuid]>,
) -> Result<(Model, SpaceRole, Option<space_goal::Model>, Vec<Model>), TaskAccessError> {
    let handle = access.handle();
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let connection = handle.transaction();
    let path = match check.path_space {
        Some(key) => Some(tenant_space(connection, caller, key).await?.0),
        None => None,
    };
    let task = resolve_task(connection, caller, path.as_ref(), check.task_id)
        .await?
        .filter(|task| path.as_ref().is_none_or(|space| task.space_id == space.id));
    if access.is_later_write() && task.is_none() {
        return Err(TaskAccessError::NotFound);
    }
    if let Some(task) = task.as_ref() {
        if let OperationAccess::Write(write) = access {
            write.check_space(&task.space_id.to_string())?;
        }
        share_agent_membership(handle, caller, task.space_id).await?;
    }
    let path_role = match path.as_ref() {
        Some(space) => Some(
            role_in_space(connection, caller, &space.id.to_string())
                .await?
                .ok_or(SpaceAccessError::NotFound)?,
        ),
        None => None,
    };
    let task = task.ok_or(TaskAccessError::NotFound)?;
    let role = match path_role {
        Some(role) => role,
        None => role_in_space(connection, caller, &task.space_id.to_string())
            .await?
            .ok_or(TaskAccessError::NotFound)?,
    };
    check_named_party(connection, &task, caller, role, check.action).await?;
    let goal = share_task_goal(connection, access, &task, planned_child.is_some()).await?;
    let also_lock = planned_child.unwrap_or_default();
    let (task, descendants) = lock_task(handle, task, (check.action, also_lock)).await?;
    let role = role_in_space(connection, caller, &task.space_id.to_string())
        .await?
        .ok_or(TaskAccessError::NotFound)?;
    check_named_party(connection, &task, caller, role, check.action).await?;
    if check.action == TaskAction::Change && !caller.is_agent() {
        return Err(TaskAccessError::PermissionRequired);
    }
    Ok((task, role, goal, descendants))
}

async fn share_task_goal(
    connection: &DatabaseTransaction,
    access: OperationAccess<'_>,
    task: &Model,
    share_goal: bool,
) -> Result<Option<space_goal::Model>, TaskAccessError> {
    if !share_goal || !matches!(access, OperationAccess::Write(_)) {
        return Ok(None);
    }
    let Some(goal_id) = task.goal_id else {
        return Ok(None);
    };
    Ok(GoalRepository::builder()
        .connection(connection)
        .build()
        .share_by_id(goal_id)
        .await?)
}

async fn check_named_party(
    connection: &DatabaseTransaction,
    task: &Model,
    caller: &Caller,
    role: SpaceRole,
    action: TaskAction,
) -> Result<(), TaskAccessError> {
    match check_party(task, caller, role, action) {
        Ok(()) => Ok(()),
        Err(error) => Err(display_error(connection, caller, task, error).await?),
    }
}

async fn waiting_error(
    connection: &DatabaseTransaction,
    task: &Model,
) -> Result<TaskAccessError, TaskAccessError> {
    let rows = PersonRequestRepository::builder()
        .connection(connection)
        .build()
        .effective_holding(
            &[task.id],
            super::request_decide::live_database_now(connection).await?,
        )
        .await?;
    let requests = rows
        .iter()
        .filter_map(|row| {
            row.number
                .map(|number| format_key(KeyKind::Request, number))
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok(TaskAccessError::Waiting {
        requests: if requests.is_empty() {
            "an open request".into()
        } else {
            requests
        },
    })
}

pub(super) async fn display_error(
    connection: &DatabaseTransaction,
    caller: &Caller,
    task: &Model,
    error: TaskAccessError,
) -> Result<TaskAccessError, TaskAccessError> {
    if matches!(error, TaskAccessError::Waiting { .. }) {
        return waiting_error(connection, task).await;
    }
    if !matches!(
        error,
        TaskAccessError::Held(_)
            | TaskAccessError::HeldByAnotherParty(_)
            | TaskAccessError::NotHolder(_)
    ) {
        return Ok(error);
    }
    let names = super::agent_names::agent_names_for(
        connection,
        &caller.tenant_id,
        &[task.space_id],
        caller.person_id(),
    )
    .await?;
    let name = task
        .holder
        .map(|id| super::agent_names::agent_name(&names, id))
        .transpose()?
        .unwrap_or_default();
    let key = format_key(KeyKind::Task, task.number);
    let since = task
        .claimed_at
        .map(|time| format!(" since {}", time.format("%H:%M UTC")))
        .unwrap_or_default();
    Ok(match error {
        TaskAccessError::Held(_) => TaskAccessError::Held(format!(
            "{key} is already claimed by {name}{since}. {HELD_ADVICE}"
        )),
        TaskAccessError::HeldByAnotherParty(_) => TaskAccessError::HeldByAnotherParty(format!(
            "{key} is already claimed by {name}{since}. {HELD_ADVICE}"
        )),
        TaskAccessError::NotHolder(_) => {
            TaskAccessError::NotHolder(format!("{key} is claimed by {name}{since}"))
        }
        error => error,
    })
}

pub(super) async fn resolve_task(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    path: Option<&space::Model>,
    task: &str,
) -> Result<Option<Model>, TaskAccessError> {
    match (ItemRef::parse(KeyKind::Task, task), path) {
        (ItemRef::Key(number), Some(space)) => Ok(TaskRepository::builder()
            .connection(transaction)
            .build()
            .by_number(&space.id.to_string(), number)
            .await?),
        (ItemRef::Key(_), None) => Ok(None),
        (ItemRef::Id(id), _) => tenant_task(transaction, caller, id).await,
    }
}

async fn tenant_task(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task_id: &str,
) -> Result<Option<Model>, TaskAccessError> {
    let task = TaskRepository::builder()
        .connection(transaction)
        .build()
        .by_random_id(task_id)
        .await?;
    if let Some(task) = task.as_ref() {
        let space = SpaceRepository::builder()
            .connection(transaction)
            .build()
            .live_by_id(&task.space_id.to_string())
            .await?;
        if space.is_none_or(|space| Some(space.tenant_id) != stored_id(&caller.tenant_id)) {
            return Err(TaskAccessError::NotFound);
        }
    }
    Ok(task)
}

fn check_party(
    task: &Model,
    caller: &Caller,
    role: SpaceRole,
    action: TaskAction,
) -> Result<(), TaskAccessError> {
    if matches!(
        action,
        TaskAction::Accept | TaskAction::Decline | TaskAction::Return | TaskAction::Verify
    ) {
        return if role == SpaceRole::Viewer {
            Err(SpaceAccessError::PermissionRequired.into())
        } else {
            Ok(())
        };
    }
    if action == TaskAction::Review {
        return check_review_party(task, caller, role);
    }
    if role != SpaceRole::Viewer
        && action != TaskAction::Claim
        && task.state == "planned"
        && task.lapsed_holder.is_some()
        && task.lapsed_holder == caller.agent_id()
    {
        return Err(TaskAccessError::ClaimLapsed(format!(
            "Your claim on T-{} lapsed at {}; T-{} is Planned again.",
            task.number,
            task.claim_lapsed_at
                .map(|at| at.format("%H:%M").to_string())
                .unwrap_or_default(),
            task.number
        )));
    }
    if role == SpaceRole::Viewer {
        return Err(if action == TaskAction::PlanChild {
            SpaceAccessError::PermissionRequired.into()
        } else {
            TaskAccessError::PermissionRequired
        });
    }
    if matches!(action, TaskAction::Claim | TaskAction::PlanChild) {
        return Ok(());
    }
    // The state refuses these, so another party's agent hears how the task ended.
    if caller.is_agent() && ended_refuses(task, action) {
        return Ok(());
    }
    if caller.is_agent()
        && matches!(task.state.as_str(), "working" | "waiting")
        && needs_holder(caller, action)
    {
        return Ok(());
    }
    let may_manage_others = matches!(
        action,
        TaskAction::Cancel | TaskAction::Delete | TaskAction::DeleteAgentFile
    ) && matches!(role, SpaceRole::Owner | SpaceRole::Admin);
    if Some(task.person_id) != stored_id(caller.person_id()) && !may_manage_others {
        return Err(TaskAccessError::PermissionRequired);
    }
    Ok(())
}

fn check_review_party(
    task: &Model,
    caller: &Caller,
    role: SpaceRole,
) -> Result<(), TaskAccessError> {
    if role == SpaceRole::Viewer {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    let allowed = if caller.is_agent() {
        task.agent_id == caller.agent_id() && Some(task.person_id) == stored_id(caller.person_id())
    } else {
        Some(task.person_id) == stored_id(caller.person_id())
    };
    if allowed {
        Ok(())
    } else {
        Err(SpaceAccessError::PermissionRequired.into())
    }
}

fn check_task_state(
    task: &Model,
    caller: &Caller,
    action: TaskAction,
) -> Result<(), TaskAccessError> {
    let held = matches!(task.state.as_str(), "working" | "waiting");
    if matches!(
        action,
        TaskAction::Accept | TaskAction::Decline | TaskAction::Return | TaskAction::Review
    ) && task.state != "done"
    {
        return Err(TaskAccessError::StateInvalid(task.state.clone()));
    }
    if action == TaskAction::Cancel && !held && (caller.is_agent() || task.state != "planned") {
        return Err(TaskAccessError::StateInvalid(task.state.clone()));
    }
    if action == TaskAction::PlanChild && !matches!(task.state.as_str(), "working" | "waiting") {
        return Err(TaskAccessError::StateInvalid(task.state.clone()));
    }
    if action == TaskAction::Claim && held && task.holder != caller.agent_id() {
        let holder = task.holder.map(|id| id.to_string()).unwrap_or_default();
        return Err(if Some(task.person_id) == stored_id(caller.person_id()) {
            TaskAccessError::Held(holder)
        } else {
            TaskAccessError::HeldByAnotherParty(holder)
        });
    }
    if held && needs_holder(caller, action) && task.holder != caller.agent_id() {
        return Err(TaskAccessError::NotHolder(
            task.holder.map(|id| id.to_string()).unwrap_or_default(),
        ));
    }
    let valid = match action {
        TaskAction::AppendCheckpoint | TaskAction::RegisterAgentFile => held,
        TaskAction::Claim => held || matches!(task.state.as_str(), "planned" | "done"),
        _ => true,
    };
    if valid {
        Ok(())
    } else if task.state == "waiting" {
        Err(TaskAccessError::Waiting {
            requests: String::new(),
        })
    } else {
        Err(TaskAccessError::StateInvalid(task.state.clone()))
    }
}

fn needs_holder(caller: &Caller, action: TaskAction) -> bool {
    matches!(
        action,
        TaskAction::AppendCheckpoint
            | TaskAction::Change
            | TaskAction::PlanChild
            | TaskAction::RegisterAgentFile
    ) || (matches!(action, TaskAction::Cancel | TaskAction::SubmitPersonRequest)
        && caller.is_agent())
}

fn ended_refuses(task: &Model, action: TaskAction) -> bool {
    matches!(task.state.as_str(), "failed" | "canceled")
        && matches!(
            action,
            TaskAction::AppendCheckpoint
                | TaskAction::Change
                | TaskAction::Claim
                | TaskAction::RegisterAgentFile
        )
}

fn unread_refusal(task: &Model, caller: &Caller, action: TaskAction) -> TaskAccessError {
    if action != TaskAction::Claim && Some(task.person_id) != stored_id(caller.person_id()) {
        TaskAccessError::PermissionRequired
    } else {
        TaskAccessError::StateInvalid(task.state.clone())
    }
}

/// Says when and why a failed or canceled task ended; a caller who can't read it gets `otherwise`.
pub(super) async fn ended_refusal(
    (state, handle, caller): (&LibraryState, OperationHandle<'_>, &Caller),
    task: &Model,
    otherwise: TaskAccessError,
) -> Result<TaskAccessError, TaskAccessError> {
    let connection = handle.transaction();
    let readable = readable_live_tasks(state, connection, Some(caller), from_ref(task)).await?;
    if !readable.contains(&task.id) {
        return Ok(otherwise);
    }
    let key = format_key(KeyKind::Task, task.number);
    let at = task
        .ended_at
        .unwrap_or(task.state_changed_at)
        .to_utc()
        .format("%b %-d, %H:%M UTC");
    let reason = super::tasks::readable_state_reason((state, caller), handle, task)
        .await?
        .map(|reason| format!(": {}", reason.trim_end_matches('.')))
        .unwrap_or_default();
    Ok(if task.state == "failed" {
        TaskAccessError::Failed(format!(
            "{key} failed at {at}{reason}. Retry it by starting a new task linked to {key}."
        ))
    } else {
        let who = ended_by(connection, caller, task).await?;
        TaskAccessError::Canceled(format!(
            "{key} was canceled by {who} at {at}{reason}. Record follow-up work by starting a new task."
        ))
    })
}

async fn ended_by(
    connection: &DatabaseTransaction,
    caller: &Caller,
    task: &Model,
) -> Result<String, DbErr> {
    if let Some(agent) = task.state_changed_agent_id {
        let names = super::agent_names::agent_names_for(
            connection,
            &caller.tenant_id,
            &[task.space_id],
            caller.person_id(),
        )
        .await?;
        return super::agent_names::agent_name(&names, agent);
    }
    let Some(person) = task.state_changed_by else {
        return Ok("Lorebay".to_owned());
    };
    let person = person.to_string();
    people_names(connection, &caller.tenant_id, from_ref(&person))
        .await?
        .remove(&person)
        .ok_or_else(|| DbErr::Type("Missing task person name".into()))
}

pub(super) async fn check_file_report(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    task: &Model,
    caller: &Caller,
) -> Result<(), TaskAccessError> {
    let connection = handle.transaction();
    if ended_refuses(task, TaskAction::RegisterAgentFile) {
        let otherwise = TaskAccessError::StateInvalid(task.state.clone());
        return Err(ended_refusal((state, handle, caller), task, otherwise).await?);
    }
    match check_task_state(task, caller, TaskAction::RegisterAgentFile) {
        Ok(()) => Ok(()),
        Err(error) => Err(display_error(connection, caller, task, error).await?),
    }
}

pub(super) fn claim_state_error(task: &Model, caller: &Caller) -> TaskAccessError {
    let hint = if task.state == "done" && Some(task.person_id) != stored_id(caller.person_id()) {
        "create a new task"
    } else {
        invalid_state_hint(&task.state)
    };
    TaskAccessError::invalid_state(task.state.clone(), hint)
}

pub(super) fn invalid_state_hint(state: &str) -> &'static str {
    match state {
        "planned" => "claim it first",
        "done" => "create a new task",
        _ => "create a new task",
    }
}

async fn lock_task(
    handle: OperationHandle<'_>,
    task: Model,
    (action, also_lock): (TaskAction, &[Uuid]),
) -> Result<(Model, Vec<Model>), TaskAccessError> {
    if let OperationHandle::Write(_) = handle
        && action == TaskAction::Cancel
    {
        // Lock open descendants and root together in ID order before any request lock.
        let mut ids =
            super::task_leases::open_descendant_ids(handle.transaction(), task.id).await?;
        ids.push(task.id);
        let mut rows = TaskRepository::builder()
            .connection(handle.transaction())
            .build()
            .lock_no_key_update(&ids)
            .await?;
        let pos = rows
            .iter()
            .position(|row| row.id == task.id)
            .ok_or(TaskAccessError::NotFound)?;
        let root = rows.remove(pos);
        return Ok((root, rows));
    }
    if let OperationHandle::Write(_) = handle
        && !also_lock.is_empty()
    {
        // One ascending lock over the parent and the blockers can't deadlock with another writer's.
        let ids: Vec<_> = also_lock.iter().copied().chain([task.id]).collect();
        TaskRepository::builder()
            .connection(handle.transaction())
            .build()
            .lock_ids(&ids)
            .await?;
    }
    let lock = match action {
        TaskAction::PlanChild | TaskAction::Review => LockType::NoKeyUpdate,
        _ => LockType::Update,
    };
    match (handle, action) {
        (OperationHandle::Write(_), TaskAction::DeleteAgentFile)
        | (OperationHandle::Read(_), _) => Ok((task, Vec::new())),
        (OperationHandle::Write(_), _) => TaskRepository::builder()
            .connection(handle.transaction())
            .build()
            .lock_by_id_with(&task.id.to_string(), lock)
            .await?
            .map(|row| (row, Vec::new()))
            .ok_or(TaskAccessError::NotFound),
    }
}
