use lorebay_messages::{Message, message};
use sea_orm::entity::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, Set};
use serde::Serialize;
use thiserror::Error;
use utoipa::ToSchema;

use super::id::primary_key;
use super::task_access::{TaskAccessError, TaskStateHint, invalid_state_hint};
use super::tasks::TaskError;
use crate::StoredReason;
use crate::domain::stored::{require_stored_id, stored_time};
use crate::entity::space_task::Model;
use crate::entity::space_task_goal_history;
use crate::repository::TaskGoalHistoryRepository;
use crate::{Caller, messages};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum TaskState {
    Canceled,
    Done,
    Failed,
    Planned,
    Waiting,
    Working,
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
pub struct TaskStateError;

impl TaskStateError {
    pub const FIELD: &str = "state";
    pub const FIELD_CODE: &str = "invalid";

    /// The field refusal's words.
    pub fn message(&self) -> Message {
        message!(messages, "core-validation-failed-task-state")
    }
}

impl TaskState {
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Planned | Self::Working | Self::Waiting)
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Canceled => "canceled",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Planned => "planned",
            Self::Waiting => "waiting",
            Self::Working => "working",
        }
    }
}

impl TryFrom<&str> for TaskState {
    type Error = TaskStateError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "canceled" => Ok(Self::Canceled),
            "done" => Ok(Self::Done),
            "failed" => Ok(Self::Failed),
            "planned" => Ok(Self::Planned),
            "waiting" => Ok(Self::Waiting),
            "working" => Ok(Self::Working),
            _ => Err(TaskStateError),
        }
    }
}

pub(in crate::domain) fn change_state(
    task: &mut Model,
    next: TaskState,
    reason: Option<StoredReason>,
    caller: &Caller,
    time: i64,
) -> Result<(), TaskError> {
    let current = TaskState::try_from(task.state.as_str())
        .map_err(|_| DbErr::Type("Invalid task state".into()))?;
    if next == TaskState::Waiting {
        return Err(TaskAccessError::invalid_state(
            task.state.clone(),
            TaskStateHint::WaitingDerived,
        )
        .into());
    }
    if current == next && reason.is_none() {
        return Ok(());
    }
    let allowed = matches!(
        (current, next),
        (TaskState::Planned, TaskState::Canceled)
            | (
                TaskState::Working,
                TaskState::Done | TaskState::Failed | TaskState::Canceled
            )
            | (
                TaskState::Waiting,
                TaskState::Done | TaskState::Failed | TaskState::Canceled
            )
    );
    if !allowed {
        return Err(transition_error(task, current, next).into());
    }
    validate_reason(next, reason.as_ref())?;
    record_state_change(task, caller, time)?;
    task.state = next.as_str().to_owned();
    StoredReason::set_task(reason.as_ref(), task);
    if matches!(
        next,
        TaskState::Done | TaskState::Failed | TaskState::Canceled
    ) {
        super::task_leases::suspend_claim(task);
    }
    task.ended_at = matches!(
        next,
        TaskState::Done | TaskState::Failed | TaskState::Canceled
    )
    .then_some(stored_time(time)?);
    // Others' work is read by the last activity, so a finish must be found no earlier than it ended.
    if next == TaskState::Done {
        task.last_activity_at = task.last_activity_at.max(stored_time(time)?);
    }
    if matches!(next, TaskState::Working | TaskState::Waiting) {
        task.holder = Some(require_stored_id(caller.agent()?)?);
    } else {
        task.holder = None;
        task.holding_sign_in_id = None;
        task.holding_session_key = None;
    }
    Ok(())
}

pub(in crate::domain) fn goal_state_group(state: &str) -> Result<&'static str, DbErr> {
    let parsed =
        TaskState::try_from(state).map_err(|_| DbErr::Type("Invalid task state".into()))?;
    Ok(if parsed.is_open() {
        "open"
    } else {
        parsed.as_str()
    })
}

pub(in crate::domain) async fn record_goal_states(
    tx: &DatabaseTransaction,
    rows: &[Model],
    at: DateTimeWithTimeZone,
) -> Result<(), DbErr> {
    let Some(first) = rows.first() else {
        return Ok(());
    };
    let repo = TaskGoalHistoryRepository::builder()
        .connection(tx)
        .tenant_id(first.tenant_id)
        .build();
    let ids = rows.iter().map(|row| row.id).collect::<Vec<_>>();
    let latest = repo.latest_changed_at(&ids).await?;
    let mut models = Vec::with_capacity(rows.len());
    for row in rows {
        let changed_at = latest.get(&row.id).copied().map_or(at, |prev| at.max(prev));
        models.push(space_task_goal_history::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(row.tenant_id),
            space_id: Set(row.space_id),
            task_id: Set(row.id),
            goal_id: Set(row.goal_id),
            state: Set(goal_state_group(&row.state)?.to_owned()),
            changed_at: Set(changed_at),
            created_at: Set(changed_at),
            updated_at: Set(changed_at),
        });
    }
    repo.upsert_many(models).await
}

pub(super) fn record_state_change(
    task: &mut Model,
    caller: &Caller,
    time: i64,
) -> Result<(), DbErr> {
    task.state_changed_by = Some(require_stored_id(&caller.person_id)?);
    task.state_changed_agent_id = caller.agent_id();
    task.state_changed_at = stored_time(time)?;
    Ok(())
}

fn validate_reason(state: TaskState, reason: Option<&StoredReason>) -> Result<(), TaskError> {
    let required = matches!(state, TaskState::Failed | TaskState::Canceled);
    let valid = match reason {
        Some(StoredReason::Coded { .. }) => required,
        Some(StoredReason::Words(value)) => {
            required && !value.trim().is_empty() && !value.contains(['\r', '\n', '\0'])
        }
        None => !required,
    };
    if valid {
        Ok(())
    } else {
        Err(TaskError::Validation {
            field: "reason",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-reason-rule"),
        })
    }
}

fn transition_error(task: &Model, current: TaskState, next: TaskState) -> TaskAccessError {
    let hint = match (current, next) {
        (TaskState::Done, TaskState::Canceled) => TaskStateHint::FinishedNotCancelable,
        (TaskState::Waiting, _) => {
            return TaskAccessError::Waiting {
                requests: String::new(),
            };
        }
        (TaskState::Working, TaskState::Planned) => TaskStateHint::EndInstead,
        _ => invalid_state_hint(&task.state),
    };
    TaskAccessError::invalid_state(task.state.clone(), hint)
}
