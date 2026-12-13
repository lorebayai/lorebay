use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;

use super::key::{ItemRef, KeyKind};
use super::space_access::{
    SpaceAccessError, SpaceRole, role_in_space, share_agent_membership, tenant_space,
};
use crate::domain::stored::stored_id;
use crate::entity::space;
use crate::entity::space_task::Model;
use crate::operation::OperationAccess;
use crate::repository::{SpaceRepository, TaskRepository};
use crate::{Caller, OperationHandle};

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TaskAccessError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("Task is already held by {0}")]
    Held(String),
    #[error("Task is held by {0} in another party")]
    HeldByAnotherParty(String),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Task not found")]
    NotFound,
    #[error("Only the holder {0} may write; claim the task to take it over")]
    NotHolder(String),
    #[error("The space role does not allow this operation")]
    PermissionRequired,
    #[error(transparent)]
    Space(#[from] SpaceAccessError),
    #[error("Operation is not allowed while the task is {0}; {hint}", hint = invalid_state_hint(.0))]
    StateInvalid(String),
    #[error("Operation is not allowed while the task is {state}; {hint}")]
    StateOperationInvalid { state: String, hint: &'static str },
}

impl TaskAccessError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Held(_) | Self::HeldByAnotherParty(_) => "task.held",
            Self::NotHolder(_) => "task.not_holder",
            Self::StateInvalid(_) | Self::StateOperationInvalid { .. } => "task.state_invalid",
            Self::NotFound => "task.not_found",
            Self::PermissionRequired => "space.permission_required",
            Self::Space(error) => error.code(),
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
    AppendCheckpoint,
    Cancel,
    Change,
    Claim,
    CompleteAgentFile,
    Delete,
    DeleteAgentFile,
    DeleteCheckpoint,
    RegisterAgentFile,
    Release,
    SubmitPersonRequest,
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
    let handle = access.handle();
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let connection = handle.transaction();
    let tasks = TaskRepository::builder().connection(connection).build();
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
        access.check_space(&task.space_id.to_string())?;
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
    let observed_state = task.state.clone();
    let task = match (handle, check.action) {
        (OperationHandle::Write(_), TaskAction::DeleteAgentFile | TaskAction::DeleteCheckpoint)
        | (OperationHandle::Read(_), _) => task,
        (OperationHandle::Write(_), _) => tasks
            .lock_by_id(&task.id.to_string())
            .await?
            .ok_or(TaskAccessError::NotFound)?,
    };
    check_named_party(connection, &task, caller, role, check.action).await?;
    if check.action == TaskAction::Claim && observed_state == "planned" && task.state != "planned" {
        return Err(display_error(connection, &task, TaskAccessError::Held(String::new())).await?);
    }
    if check.action == TaskAction::Change && !caller.is_agent() {
        return Err(TaskAccessError::PermissionRequired);
    }
    if let Err(error) = check_task_state(&task, caller, check.action) {
        return Err(display_error(connection, &task, error).await?);
    }
    Ok(task)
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
        Err(error) => Err(display_error(connection, task, error).await?),
    }
}

async fn display_error(
    connection: &DatabaseTransaction,
    task: &Model,
    error: TaskAccessError,
) -> Result<TaskAccessError, TaskAccessError> {
    if !matches!(
        error,
        TaskAccessError::Held(_)
            | TaskAccessError::HeldByAnotherParty(_)
            | TaskAccessError::NotHolder(_)
    ) {
        return Ok(error);
    }
    let names = super::agent_names::agent_names(connection, &[task.space_id]).await?;
    let name = task
        .holder
        .map(|id| super::agent_names::agent_name(&names, id))
        .transpose()?
        .unwrap_or_default();
    Ok(match error {
        TaskAccessError::Held(_) => TaskAccessError::Held(name),
        TaskAccessError::HeldByAnotherParty(_) => TaskAccessError::HeldByAnotherParty(name),
        TaskAccessError::NotHolder(_) => TaskAccessError::NotHolder(name),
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
            .by_id(&task.space_id.to_string())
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
    if role == SpaceRole::Viewer {
        return Err(TaskAccessError::PermissionRequired);
    }
    if action == TaskAction::Claim {
        if !matches!(task.state.as_str(), "planned" | "working" | "waiting") {
            return Err(claim_state_error(task, caller));
        }
        if task.state == "planned" || Some(task.person_id) == stored_id(caller.person_id()) {
            return Ok(());
        }
        return Err(TaskAccessError::HeldByAnotherParty(
            task.holder.map(|id| id.to_string()).unwrap_or_default(),
        ));
    }
    let may_manage_others = matches!(
        action,
        TaskAction::Cancel
            | TaskAction::Delete
            | TaskAction::DeleteAgentFile
            | TaskAction::DeleteCheckpoint
    ) && matches!(role, SpaceRole::Owner | SpaceRole::Admin);
    if (Some(task.person_id) != stored_id(caller.person_id()) && !may_manage_others)
        || role == SpaceRole::Viewer
    {
        return Err(TaskAccessError::PermissionRequired);
    }
    Ok(())
}

fn check_task_state(
    task: &Model,
    caller: &Caller,
    action: TaskAction,
) -> Result<(), TaskAccessError> {
    let held = matches!(task.state.as_str(), "working" | "waiting");
    let needs_holder =
        matches!(
            action,
            TaskAction::AppendCheckpoint
                | TaskAction::Change
                | TaskAction::RegisterAgentFile
                | TaskAction::Release
        ) || (matches!(action, TaskAction::Cancel | TaskAction::SubmitPersonRequest)
            && caller.is_agent());
    if held && needs_holder && task.holder != caller.agent_id() {
        return Err(TaskAccessError::NotHolder(
            task.holder.map(|id| id.to_string()).unwrap_or_default(),
        ));
    }
    let valid = match action {
        TaskAction::AppendCheckpoint | TaskAction::RegisterAgentFile => held,
        TaskAction::Release => task.state == "working",
        TaskAction::Claim => held || task.state == "planned",
        _ => true,
    };
    if valid {
        Ok(())
    } else if action == TaskAction::Claim {
        Err(claim_state_error(task, caller))
    } else if action == TaskAction::Release && task.state == "planned" {
        Err(TaskAccessError::invalid_state(
            task.state.clone(),
            "only a working task can be released",
        ))
    } else {
        Err(TaskAccessError::StateInvalid(task.state.clone()))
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
        "done" => "reopen it first",
        "waiting" => "resume it first",
        _ => "create a new task",
    }
}
