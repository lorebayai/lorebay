use crate::repository::unique_uuids;
use std::iter::once;
use std::slice::from_ref;

use lorebay_messages::{Message, TimeStyle, Value, message};
use sea_orm::{DatabaseTransaction, DbErr, sea_query::LockType};
use thiserror::Error;
use uuid::Uuid;

use super::goals::lookup_used_tasks;
use super::key::{ItemRef, KeyKind, format_key};
use super::live::readable_live_tasks;
use super::people::people_names;
use super::space_access::{
    SpaceAccessError, SpaceRole, local_viewer_refusal, role_in_space, share_agent_membership,
    tenant_space,
};
use crate::domain::stored::stored_id;
use crate::entity::space;
use crate::entity::space_goal;
use crate::entity::space_task::Model;
use crate::operation::{OperationAccess, boxed};
use crate::repository::{
    GoalRepository, MemberRepository, PersonRequestRepository, SpaceRepository, TaskRepository,
};
use crate::{
    Caller, LibraryState, NewRoundUsed, OperationHandle, SpaceEntry, WriteOperation, messages,
    open_space,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TaskStateHint {
    ClaimFirst,
    CreateNew,
    EndInstead,
    FinishedNotCancelable,
    GoalInactive,
    WaitingDerived,
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
#[non_exhaustive]
pub enum TaskAccessError {
    Canceled(Message),
    ClaimLapsed(Message),
    #[error(transparent)]
    Database(#[from] DbErr),
    Failed(Message),
    Held(Message),
    HeldByAnotherParty(Message),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    NotFound,
    NotHolder(Message),
    PermissionRequired,
    #[error(transparent)]
    Space(#[from] SpaceAccessError),
    StateInvalid(String),
    StateOperationInvalid {
        state: String,
        hint: TaskStateHint,
    },
    StateRefused(Message),
    Waiting {
        requests: String,
    },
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
            Self::StateInvalid(_)
            | Self::StateOperationInvalid { .. }
            | Self::StateRefused(_)
            | Self::Waiting { .. } => "task.state_invalid",
            Self::NotFound => "task.not_found",
            Self::PermissionRequired => "access.role_not_allowed",
            Self::Space(error) => error.code(),
        }
    }

    /// The refusal's words; none for a failure that answers as a server error.
    pub fn message(&self) -> Message {
        match self {
            Self::Canceled(detail)
            | Self::ClaimLapsed(detail)
            | Self::Failed(detail)
            | Self::Held(detail)
            | Self::HeldByAnotherParty(detail)
            | Self::NotHolder(detail)
            | Self::StateRefused(detail) => detail.clone(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::NotFound => message!(messages, "task-not-found"),
            Self::PermissionRequired => message!(messages, "core-access-role-not-allowed"),
            Self::Space(error) => error.message(),
            Self::StateInvalid(state) => invalid_state_message(state, invalid_state_hint(state)),
            Self::StateOperationInvalid { state, hint } => invalid_state_message(state, *hint),
            Self::Waiting { requests } => waiting_message(requests),
        }
    }

    pub(super) fn invalid_state(state: impl Into<String>, hint: TaskStateHint) -> Self {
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
    AddFile,
    AppendCheckpoint,
    Cancel,
    Change,
    Claim,
    CompleteAgentFile,
    CompletePersonFile,
    Decline,
    Delete,
    File,
    PlanChild,
    RegisterAgentFile,
    RemoveBlocker,
    Return,
    Review,
    SubmitPersonRequest,
    Suggest,
    Verify,
}

#[derive(Clone, Copy, Debug, typed_builder::TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TaskCheck<'a> {
    pub task_id: &'a str,
    pub path_space: Option<&'a str>,
    pub action: TaskAction,
}

#[derive(Clone, Debug, Default, typed_builder::TypedBuilder)]
#[builder(field_defaults(default = None, setter(into)))]
pub(super) struct GoalLocks {
    pub current: Option<space_goal::Model>,
    pub target: Option<space_goal::Model>,
    #[builder(default = Vec::new())]
    pub used_tasks: Vec<Option<Model>>,
}

enum GoalLock<'a> {
    Checkpoint(&'a [NewRoundUsed]),
    Filing(Option<&'a str>),
    None,
    PlannedChild(&'a [Uuid]),
}

pub(super) async fn check_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<Model, TaskAccessError> {
    Ok(
        boxed(|| checked_task(access, caller, check, GoalLock::None))
            .await?
            .0,
    )
}

/// Locks the task together with its current goal and optional target goal in ID order.
pub(super) async fn check_file_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
    target_goal: Option<&str>,
) -> Result<(Model, GoalLocks), TaskAccessError> {
    let (task, goals, _) =
        boxed(|| checked_task(access, caller, check, GoalLock::Filing(target_goal))).await?;
    Ok((task, goals))
}

/// Also locks `also_lock`, a planned child's blockers, when the action is `PlanChild`.
pub(super) async fn check_task_with_goal(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
    also_lock: &[Uuid],
) -> Result<(Model, Option<space_goal::Model>), TaskAccessError> {
    let (task, goals, _) =
        boxed(|| checked_task(access, caller, check, GoalLock::PlannedChild(also_lock))).await?;
    Ok((task, goals.current))
}

pub(super) async fn check_checkpoint_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
    used: &[NewRoundUsed],
) -> Result<(Model, GoalLocks, Vec<Model>), TaskAccessError> {
    let lock = if used.is_empty() {
        GoalLock::PlannedChild(&[])
    } else {
        GoalLock::Checkpoint(used)
    };
    boxed(|| checked_task(access, caller, check, lock)).await
}

/// Locks open descendants together with the root in ascending ID order for `TaskAction::Cancel`.
pub(super) async fn check_cancel_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<(Model, Vec<Model>), TaskAccessError> {
    let (task, _, descendants) =
        boxed(|| checked_task(access, caller, check, GoalLock::None)).await?;
    Ok((task, descendants))
}

fn required_state(access: OperationAccess<'_>) -> Result<&LibraryState, TaskAccessError> {
    access
        .state()
        .ok_or_else(|| TaskAccessError::Internal(anyhow::anyhow!("Task check requires state")))
}

async fn checked_task(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
    goal_lock: GoalLock<'_>,
) -> Result<(Model, GoalLocks, Vec<Model>), TaskAccessError> {
    let state = required_state(access)?;
    let (task, role, goals, descendants) =
        check_task_party_with_goal(access, state, caller, check, goal_lock).await?;
    if let OperationAccess::Write(write) = access {
        open_space(write, task.space_id, SpaceEntry::Target(role)).await?;
        if ended_refuses(&task, check.action) {
            let otherwise = unread_refusal(&task, caller, check.action);
            let at = (write.state(), write.handle(), caller);
            return Err(ended_refusal(at, &task, otherwise).await?);
        }
    }
    if let Err(error) = check_task_state(&task, caller, check.action) {
        let at = (state, access.handle().transaction());
        return Err(display_error(at, caller, &task, error).await?);
    }
    Ok((task, goals, descendants))
}

pub(super) async fn check_task_party(
    access: OperationAccess<'_>,
    caller: &Caller,
    check: TaskCheck<'_>,
) -> Result<(Model, SpaceRole), TaskAccessError> {
    let state = required_state(access)?;
    let (task, role, _, _) = check_task_party_with_goal(
        access,
        state,
        caller,
        check,
        if check.action == TaskAction::Claim {
            GoalLock::PlannedChild(&[])
        } else {
            GoalLock::None
        },
    )
    .await?;
    Ok((task, role))
}

async fn check_task_party_with_goal(
    access: OperationAccess<'_>,
    state: &LibraryState,
    caller: &Caller,
    check: TaskCheck<'_>,
    goal_lock: GoalLock<'_>,
) -> Result<(Model, SpaceRole, GoalLocks, Vec<Model>), TaskAccessError> {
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
            role_in_space(handle, caller, &space.id.to_string())
                .await?
                .ok_or(SpaceAccessError::NotFound)?,
        ),
        None => None,
    };
    let task = task.ok_or(TaskAccessError::NotFound)?;
    record_task_write_target(access, task.random_id, task.space_id);
    let role = match path_role {
        Some(role) => role,
        None => role_in_space(handle, caller, &task.space_id.to_string())
            .await?
            .ok_or(TaskAccessError::NotFound)?,
    };
    let role = share_person_filing_role(access, caller, &task, check.action, role).await?;
    check_named_party((state, connection), &task, caller, role, check.action).await?;
    if check.action == TaskAction::Change && !caller.is_agent() {
        return Err(TaskAccessError::PermissionRequired);
    }
    let (task, goals, descendants) =
        lock_task_with_goals(handle, access, task, check.action, goal_lock).await?;
    let role = if person_filing(caller, check.action) {
        role
    } else {
        role_in_space(handle, caller, &task.space_id.to_string())
            .await?
            .ok_or(TaskAccessError::NotFound)?
    };
    check_named_party((state, connection), &task, caller, role, check.action).await?;
    Ok((task, role, goals, descendants))
}

fn record_task_write_target(access: OperationAccess<'_>, task_id: Uuid, space_id: Uuid) {
    let OperationAccess::Write(write) = access else {
        return;
    };
    match write.current_operation() {
        Some(op) if op.targets_space() => {
            lorebay_http::record_write_target_if_unset(Some(space_id));
        }
        Some(WriteOperation::CompleteAgentFile) => {}
        Some(WriteOperation::RefuseAgentFile) => {
            lorebay_http::record_write_target_if_unset(Some(task_id));
        }
        _ => lorebay_http::record_write_target(Some(task_id)),
    }
}

async fn share_person_filing_role(
    access: OperationAccess<'_>,
    caller: &Caller,
    task: &Model,
    action: TaskAction,
    fallback: SpaceRole,
) -> Result<SpaceRole, TaskAccessError> {
    if action == TaskAction::Cancel
        && !caller.is_agent()
        && let OperationAccess::Write(write) = access
    {
        MemberRepository::builder()
            .connection(write.transaction())
            .build()
            .share_space(&task.space_id.to_string())
            .await?;
        return Ok(fallback);
    }
    if !person_filing(caller, action) {
        return Ok(fallback);
    }
    let OperationAccess::Write(write) = access else {
        return Ok(fallback);
    };
    let member = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_person(task.space_id, caller.person_id())
        .await?
        .ok_or(TaskAccessError::NotFound)?;
    SpaceRole::try_from(member.role.as_str())
        .map_err(|error| TaskAccessError::Internal(error.into()))
}

fn person_filing(caller: &Caller, action: TaskAction) -> bool {
    !caller.is_agent()
        && matches!(
            action,
            TaskAction::AddFile | TaskAction::CompletePersonFile | TaskAction::File
        )
}

async fn lock_task_with_goals(
    handle: OperationHandle<'_>,
    access: OperationAccess<'_>,
    observed: Model,
    action: TaskAction,
    goal_lock: GoalLock<'_>,
) -> Result<(Model, GoalLocks, Vec<Model>), TaskAccessError> {
    let OperationAccess::Write(write) = access else {
        return Ok((observed, GoalLocks::default(), Vec::new()));
    };
    let connection = handle.transaction();
    if action == TaskAction::Cancel {
        return lock_cancel_task(access, observed).await;
    }
    let (task, goals, related) = match goal_lock {
        GoalLock::None => {
            let (task, related) = if action == TaskAction::Delete {
                (lock_delete_task(write, observed).await?, Vec::new())
            } else {
                lock_task(handle, observed, (action, &[])).await?
            };
            return Ok((task, GoalLocks::default(), related));
        }
        GoalLock::Checkpoint(used) => lock_checkpoint_tasks(handle, &observed, used).await?,
        GoalLock::PlannedChild(also_lock) => {
            let current = lock_goal_by_id(connection, observed.goal_id).await?;
            let (task, related) = lock_task(handle, observed.clone(), (action, also_lock)).await?;
            (task, GoalLocks::builder().current(current).build(), related)
        }
        GoalLock::Filing(target_ref) => {
            let goals = lock_filing_goals(connection, &observed, target_ref).await?;
            let (task, related) = lock_task(handle, observed.clone(), (action, &[])).await?;
            (task, goals, related)
        }
    };
    if task.goal_id != observed.goal_id {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    Ok((task, goals, related))
}

async fn lock_checkpoint_tasks(
    handle: OperationHandle<'_>,
    observed: &Model,
    used: &[NewRoundUsed],
) -> Result<(Model, GoalLocks, Vec<Model>), TaskAccessError> {
    let tx = handle.transaction();
    let current = lock_goal_by_id(tx, observed.goal_id).await?;
    let used_tasks = if current.is_some() {
        lookup_used_tasks(tx, observed.space_id, used).await?
    } else {
        Vec::new()
    };
    let ids = used_tasks
        .iter()
        .flatten()
        .filter(|task| task.goal_id == observed.goal_id)
        .map(|task| task.id);
    let (task, mut locked) = lock_task_and_related(tx, observed.id, ids).await?;
    locked.push(task.clone());
    Ok((
        task,
        GoalLocks::builder()
            .current(current)
            .used_tasks(used_tasks)
            .build(),
        locked,
    ))
}

async fn lock_delete_task(
    write: &crate::Write<'_>,
    observed: Model,
) -> Result<Model, TaskAccessError> {
    let repo = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let ids = repo
        .deletion_dependents(observed.tenant_id, observed.space_id, observed.id)
        .await?;
    let (task, rows) =
        lock_task_and_related(write.transaction(), observed.id, ids.into_iter()).await?;
    let dependents = repo
        .deletion_dependents(task.tenant_id, task.space_id, task.id)
        .await?;
    if dependents
        .iter()
        .any(|id| rows.binary_search_by_key(id, |row| row.id).is_err())
    {
        write.mark_stale_plan();
        return Err(SpaceAccessError::StalePlan.into());
    }
    Ok(task)
}

// Take the root's stronger lock at its UUID position, interleaved with other task writers.
async fn lock_task_and_related(
    tx: &DatabaseTransaction,
    root: Uuid,
    related: impl Iterator<Item = Uuid>,
) -> Result<(Model, Vec<Model>), TaskAccessError> {
    let repo = TaskRepository::builder().connection(tx).build();
    let (before, after): (Vec<_>, Vec<_>) =
        related.filter(|id| *id != root).partition(|id| *id < root);
    let mut rows = repo.lock_no_key_update(&before).await?;
    let task = repo
        .lock_by_id(&root.to_string())
        .await?
        .ok_or(TaskAccessError::NotFound)?;
    rows.extend(repo.lock_no_key_update(&after).await?);
    Ok((task, rows))
}

async fn lock_goal_by_id(
    connection: &DatabaseTransaction,
    goal_id: Option<Uuid>,
) -> Result<Option<space_goal::Model>, TaskAccessError> {
    let Some(goal_id) = goal_id else {
        return Ok(None);
    };
    let repository = GoalRepository::builder().connection(connection).build();
    Ok(repository.lock_by_ids(&[goal_id]).await?.into_iter().next())
}

async fn lock_filing_goals(
    connection: &DatabaseTransaction,
    task: &Model,
    target_ref: Option<&str>,
) -> Result<GoalLocks, TaskAccessError> {
    let repo = GoalRepository::builder().connection(connection).build();
    let target_id = match target_ref {
        Some(reference) => repo
            .by_space_and_number(task.space_id, reference)
            .await?
            .map(|row| row.id),
        None => None,
    };
    let mut ids: Vec<Uuid> = task.goal_id.into_iter().chain(target_id).collect();
    ids.sort_unstable();
    ids.dedup();
    let rows = repo.lock_by_ids(&ids).await?;
    let current = task
        .goal_id
        .and_then(|id| rows.iter().find(|row| row.id == id).cloned());
    let target = target_id.and_then(|id| rows.iter().find(|row| row.id == id).cloned());
    Ok(GoalLocks::builder().current(current).target(target).build())
}

async fn check_named_party(
    (state, connection): (&LibraryState, &DatabaseTransaction),
    task: &Model,
    caller: &Caller,
    role: SpaceRole,
    action: TaskAction,
) -> Result<(), TaskAccessError> {
    if caller.is_agent() && role == SpaceRole::Viewer {
        let space = SpaceRepository::builder()
            .connection(connection)
            .build()
            .live_by_id(&task.space_id.to_string())
            .await?
            .ok_or(TaskAccessError::NotFound)?;
        if let Some(refusal) = local_viewer_refusal(connection, caller, &space).await? {
            return Err(refusal.into());
        }
    }
    match check_party(task, caller, role, action) {
        Ok(()) => Ok(()),
        Err(error) => Err(display_error((state, connection), caller, task, error).await?),
    }
}

async fn waiting_error(
    (state, connection): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    task: &Model,
) -> Result<TaskAccessError, TaskAccessError> {
    let concealed = super::request_reads::conceals_request_details(state, connection, caller)
        .await
        .map_err(|error| {
            error
                .downcast::<crate::CallerError>()
                .map_or_else(TaskAccessError::Internal, |error| {
                    TaskAccessError::Space(SpaceAccessError::Caller(error))
                })
        })?;
    let db_now = super::request_decide::live_database_now(connection).await?;
    let reopened = super::goals::reopened_gates(
        connection,
        super::goals::GateScope::Tasks(&[task.id]),
        db_now,
    )
    .await?;
    let rows = PersonRequestRepository::builder()
        .connection(connection)
        .build()
        .effective_holding(&[task.id], db_now, &reopened)
        .await?;
    if concealed {
        let ids = rows
            .iter()
            .map(|row| (row.id, row.space_id))
            .collect::<Vec<_>>();
        let addresses = super::request_reads::request_id_addresses(
            connection,
            &state.settings().web_base,
            &caller.tenant_id,
            &ids,
        )
        .await
        .map_err(anyhow::Error::from)?;
        return Ok(TaskAccessError::Waiting {
            requests: addresses.join(", "),
        });
    }
    let requests = rows
        .iter()
        .filter_map(|row| {
            row.number
                .map(|number| format_key(KeyKind::Request, number))
        })
        .collect::<Vec<_>>()
        .join(", ");
    Ok(TaskAccessError::Waiting { requests })
}

async fn lapsed_error(
    (state, connection): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    task: &Model,
) -> Result<TaskAccessError, TaskAccessError> {
    let at = match task.claim_lapsed_at {
        Some(at) => {
            state
                .reader_time(connection, caller, at.to_utc(), TimeStyle::Time)
                .await?
        }
        None => Value::Text(String::new()),
    };
    Ok(TaskAccessError::ClaimLapsed(message!(
        messages,
        "core-task-claim-lapsed",
        task = Value::Text(format_key(KeyKind::Task, task.number)),
        at = at
    )))
}

pub(super) async fn display_error(
    (state, connection): (&LibraryState, &DatabaseTransaction),
    caller: &Caller,
    task: &Model,
    error: TaskAccessError,
) -> Result<TaskAccessError, TaskAccessError> {
    if matches!(error, TaskAccessError::Waiting { .. }) {
        return waiting_error((state, connection), caller, task).await;
    }
    if matches!(error, TaskAccessError::ClaimLapsed(_)) {
        return lapsed_error((state, connection), caller, task).await;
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
    let since = match task.claimed_at {
        Some(time) => Some(
            state
                .reader_time(connection, caller, time.to_utc(), TimeStyle::Clock)
                .await?,
        ),
        None => None,
    };
    let detail = held_message(&error, key, name, since);
    Ok(match error {
        TaskAccessError::Held(_) => TaskAccessError::Held(detail),
        TaskAccessError::HeldByAnotherParty(_) => TaskAccessError::HeldByAnotherParty(detail),
        TaskAccessError::NotHolder(_) => TaskAccessError::NotHolder(detail),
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
    if space_writer_can_act(action) {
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
        return Err(TaskAccessError::ClaimLapsed(Message::default()));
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
        TaskAction::Cancel | TaskAction::Delete | TaskAction::File | TaskAction::RemoveBlocker
    ) && matches!(role, SpaceRole::Owner | SpaceRole::Admin);
    if Some(task.person_id) != stored_id(caller.person_id()) && !may_manage_others {
        return Err(TaskAccessError::PermissionRequired);
    }
    Ok(())
}

fn space_writer_can_act(action: TaskAction) -> bool {
    matches!(
        action,
        TaskAction::Accept
            | TaskAction::AddFile
            | TaskAction::CompletePersonFile
            | TaskAction::Decline
            | TaskAction::Return
            | TaskAction::Suggest
            | TaskAction::Verify
    )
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
    if matches!(action, TaskAction::Cancel | TaskAction::RemoveBlocker)
        && !held
        && (caller.is_agent() || task.state != "planned")
    {
        return Err(TaskAccessError::StateInvalid(task.state.clone()));
    }
    if action == TaskAction::PlanChild && !matches!(task.state.as_str(), "working" | "waiting") {
        return Err(TaskAccessError::StateInvalid(task.state.clone()));
    }
    if action == TaskAction::Claim && held && task.holder != caller.agent_id() {
        return Err(if Some(task.person_id) == stored_id(caller.person_id()) {
            TaskAccessError::Held(Message::default())
        } else {
            TaskAccessError::HeldByAnotherParty(Message::default())
        });
    }
    if held && needs_holder(caller, action) && task.holder != caller.agent_id() {
        return Err(TaskAccessError::NotHolder(Message::default()));
    }
    let valid = match action {
        TaskAction::AppendCheckpoint | TaskAction::RegisterAgentFile | TaskAction::Suggest => held,
        TaskAction::Claim => held || matches!(task.state.as_str(), "planned" | "done"),
        _ => true,
    };
    if valid {
        Ok(())
    } else if action == TaskAction::RegisterAgentFile {
        Err(file_state_error(task))
    } else if task.state == "waiting" {
        Err(TaskAccessError::Waiting {
            requests: String::new(),
        })
    } else {
        Err(TaskAccessError::StateInvalid(task.state.clone()))
    }
}

fn file_state_error(task: &Model) -> TaskAccessError {
    let key = Value::Text(format_key(KeyKind::Task, task.number));
    match task.state.as_str() {
        "done" => TaskAccessError::StateRefused(message!(
            messages,
            "core-task-state-invalid-file-done",
            task = key
        )),
        "planned" => TaskAccessError::StateRefused(message!(
            messages,
            "core-task-state-invalid-file-planned",
            task = key
        )),
        _ => TaskAccessError::StateInvalid(task.state.clone()),
    }
}

fn needs_holder(caller: &Caller, action: TaskAction) -> bool {
    matches!(
        action,
        TaskAction::AppendCheckpoint
            | TaskAction::Change
            | TaskAction::PlanChild
            | TaskAction::RegisterAgentFile
    ) || (matches!(
        action,
        TaskAction::Cancel | TaskAction::File | TaskAction::SubmitPersonRequest
    ) && caller.is_agent())
}

fn ended_refuses(task: &Model, action: TaskAction) -> bool {
    matches!(task.state.as_str(), "failed" | "canceled")
        && matches!(
            action,
            TaskAction::AddFile
                | TaskAction::AppendCheckpoint
                | TaskAction::Change
                | TaskAction::Claim
                | TaskAction::File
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
    let key = Value::Text(format_key(KeyKind::Task, task.number));
    let at = task.ended_at.unwrap_or(task.state_changed_at).to_utc();
    let at = state
        .reader_time(connection, caller, at, TimeStyle::DateClock)
        .await?;
    let reason = super::tasks::readable_state_reason((state, caller), handle, task)
        .await?
        .map(|reason| Value::Text(reason.trim_end_matches('.').to_owned()));
    Ok(if task.state == "failed" {
        let detail = match reason {
            Some(reason) => message!(
                messages,
                "core-task-failed-reason",
                task = key,
                at = at,
                reason = reason
            ),
            None => message!(messages, "core-task-failed", task = key, at = at),
        };
        TaskAccessError::Failed(detail)
    } else {
        let who = ended_by(connection, caller, task).await?.map(Value::Text);
        TaskAccessError::Canceled(canceled_words(key, at, who, reason))
    })
}

fn canceled_words(key: Value, at: Value, who: Option<Value>, reason: Option<Value>) -> Message {
    match (who, reason) {
        (Some(who), Some(reason)) => message!(
            messages,
            "core-task-canceled-reason",
            task = key,
            who = who,
            at = at,
            reason = reason
        ),
        (Some(who), None) => message!(
            messages,
            "core-task-canceled",
            task = key,
            who = who,
            at = at
        ),
        (None, Some(reason)) => message!(
            messages,
            "core-task-canceled-reason-unattributed",
            task = key,
            at = at,
            reason = reason
        ),
        (None, None) => message!(
            messages,
            "core-task-canceled-unattributed",
            task = key,
            at = at
        ),
    }
}

async fn ended_by(
    connection: &DatabaseTransaction,
    caller: &Caller,
    task: &Model,
) -> Result<Option<String>, DbErr> {
    if let Some(agent) = task.state_changed_agent_id {
        let names = super::agent_names::agent_names_for(
            connection,
            &caller.tenant_id,
            &[task.space_id],
            caller.person_id(),
        )
        .await?;
        return super::agent_names::agent_name(&names, agent).map(Some);
    }
    let Some(person) = task.state_changed_by else {
        return Ok(None);
    };
    let person = person.to_string();
    people_names(connection, &caller.tenant_id, from_ref(&person))
        .await?
        .remove(&person)
        .map(Some)
        .ok_or_else(|| DbErr::Type("Missing task person name".into()))
}

pub(super) async fn check_file_report(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    task: &Model,
    caller: &Caller,
) -> Result<(), TaskAccessError> {
    let connection = handle.transaction();
    let action = if caller.is_agent() {
        TaskAction::RegisterAgentFile
    } else {
        TaskAction::AddFile
    };
    if ended_refuses(task, action) {
        let otherwise = TaskAccessError::StateInvalid(task.state.clone());
        return Err(ended_refusal((state, handle, caller), task, otherwise).await?);
    }
    match check_task_state(task, caller, action) {
        Ok(()) => Ok(()),
        Err(error) => Err(display_error((state, connection), caller, task, error).await?),
    }
}

pub(super) fn claim_state_error(task: &Model, caller: &Caller) -> TaskAccessError {
    let hint = if task.state == "done" && Some(task.person_id) != stored_id(caller.person_id()) {
        TaskStateHint::CreateNew
    } else {
        invalid_state_hint(&task.state)
    };
    TaskAccessError::invalid_state(task.state.clone(), hint)
}

pub(super) fn invalid_state_hint(state: &str) -> TaskStateHint {
    match state {
        "planned" => TaskStateHint::ClaimFirst,
        "done" => TaskStateHint::CreateNew,
        _ => TaskStateHint::CreateNew,
    }
}

fn held_message(
    error: &TaskAccessError,
    key: String,
    name: String,
    since: Option<Value>,
) -> Message {
    let task = Value::Text(key);
    let name = Value::Text(name);
    match (error, since) {
        (TaskAccessError::NotHolder(_), Some(since)) => message!(
            messages,
            "core-task-not-holder-since",
            task = task,
            name = name,
            since = since
        ),
        (TaskAccessError::NotHolder(_), None) => {
            message!(messages, "core-task-not-holder", task = task, name = name)
        }
        (_, Some(since)) => message!(
            messages,
            "core-task-held-since",
            task = task,
            name = name,
            since = since
        ),
        (_, None) => message!(messages, "core-task-held", task = task, name = name),
    }
}

fn invalid_state_message(state: &str, hint: TaskStateHint) -> Message {
    let state = Value::Text(state.to_owned());
    match hint {
        TaskStateHint::ClaimFirst => {
            message!(messages, "core-task-state-invalid-planned", state = state)
        }
        TaskStateHint::CreateNew => {
            message!(messages, "core-task-state-invalid-other", state = state)
        }
        TaskStateHint::WaitingDerived => message!(
            messages,
            "core-task-state-invalid-waiting-derived",
            state = state
        ),
        TaskStateHint::FinishedNotCancelable => message!(
            messages,
            "core-task-state-invalid-done-cancel",
            state = state
        ),
        TaskStateHint::EndInstead => message!(
            messages,
            "core-task-state-invalid-working-planned",
            state = state
        ),
        TaskStateHint::GoalInactive => message!(
            messages,
            "core-task-state-invalid-goal-inactive",
            state = state
        ),
    }
}

fn waiting_message(requests: &str) -> Message {
    if requests.is_empty() {
        message!(messages, "core-task-state-invalid-waiting-generic")
    } else {
        message!(
            messages,
            "core-task-state-invalid-waiting",
            requests = Value::Text(requests.to_owned())
        )
    }
}

async fn lock_task(
    handle: OperationHandle<'_>,
    task: Model,
    (action, also_lock): (TaskAction, &[Uuid]),
) -> Result<(Model, Vec<Model>), TaskAccessError> {
    if let OperationHandle::Write(..) = handle
        && action == TaskAction::Cancel
    {
        // Lock open descendants and root together in ID order before any request lock.
        let mut ids =
            super::task_leases::open_descendant_ids(handle.transaction(), &[task.id]).await?;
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
    if let OperationHandle::Write(..) = handle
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
        TaskAction::AddFile
        | TaskAction::Change
        | TaskAction::CompletePersonFile
        | TaskAction::File
        | TaskAction::PlanChild
        | TaskAction::RemoveBlocker
        | TaskAction::Review => LockType::NoKeyUpdate,
        _ => LockType::Update,
    };
    match (handle, action) {
        (OperationHandle::Read(..), _) => Ok((task, Vec::new())),
        (OperationHandle::Write(..), _) => TaskRepository::builder()
            .connection(handle.transaction())
            .build()
            .lock_by_id_with(&task.id.to_string(), lock)
            .await?
            .map(|row| (row, Vec::new()))
            .ok_or(TaskAccessError::NotFound),
    }
}

async fn lock_cancel_task(
    access: OperationAccess<'_>,
    observed: Model,
) -> Result<(Model, GoalLocks, Vec<Model>), TaskAccessError> {
    let handle = access.handle();
    let tx = handle.transaction();
    let mut ids = super::task_leases::open_descendant_ids(tx, &[observed.id]).await?;
    ids.push(observed.id);
    let tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&ids)
        .await?;
    let goals = GoalRepository::builder()
        .connection(tx)
        .build()
        .lock_by_ids(&unique_uuids(
            &tasks.iter().filter_map(|t| t.goal_id).collect::<Vec<_>>(),
        ))
        .await?;
    let (task, descendants) = lock_task(handle, observed, (TaskAction::Cancel, &[])).await?;
    if once(&task).chain(descendants.iter()).any(|t| {
        tasks
            .iter()
            .find(|old| old.id == t.id)
            .is_none_or(|old| old.goal_id != t.goal_id)
            || t.goal_id
                .is_some_and(|id| !goals.iter().any(|g| g.id == id))
    }) {
        if let OperationAccess::Write(write) = access {
            write.mark_stale_plan();
        }
        return Err(SpaceAccessError::StalePlan.into());
    }
    Ok((task, GoalLocks::default(), descendants))
}
