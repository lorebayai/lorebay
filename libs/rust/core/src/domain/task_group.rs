use lorebay_messages::{Message, message};
use serde::Serialize;
use thiserror::Error;

use super::TaskState;
use crate::messages;

/// How long a Done task stays in Done, in milliseconds.
pub const DONE_WINDOW_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// A task's group, by whose move it is; list order is TaskGroup::ORDER.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskGroup {
    Canceled,
    Done,
    FailedOrQuiet,
    Planned,
    Returned,
    ToReview,
    WaitingOnPeople,
    Working,
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
pub struct TaskGroupError;

impl TaskGroupError {
    pub const FIELD: &str = "group";
    pub const FIELD_CODE: &str = "invalid";

    pub const fn field(&self) -> &'static str {
        Self::FIELD
    }

    /// The field refusal's words.
    pub fn message(&self) -> Message {
        message!(messages, "core-validation-failed-task-group")
    }
}

impl TaskGroup {
    pub const ORDER: [Self; 8] = [
        Self::WaitingOnPeople,
        Self::ToReview,
        Self::FailedOrQuiet,
        Self::Returned,
        Self::Working,
        Self::Planned,
        Self::Done,
        Self::Canceled,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Canceled => "canceled",
            Self::Done => "done",
            Self::FailedOrQuiet => "failed_or_quiet",
            Self::Planned => "planned",
            Self::Returned => "returned",
            Self::ToReview => "to_review",
            Self::WaitingOnPeople => "waiting_on_people",
            Self::Working => "working",
        }
    }

    /// The representative state; Failed or quiet also includes quiet Working tasks.
    pub const fn state(self) -> TaskState {
        match self {
            Self::Canceled => TaskState::Canceled,
            Self::Done | Self::Returned | Self::ToReview => TaskState::Done,
            Self::FailedOrQuiet => TaskState::Failed,
            Self::Planned => TaskState::Planned,
            Self::WaitingOnPeople => TaskState::Waiting,
            Self::Working => TaskState::Working,
        }
    }

    /// None for a task Done longer than the Done window.
    pub const fn of(state: TaskState, state_changed_at: i64, now: i64) -> Option<Self> {
        Some(match state {
            TaskState::Canceled => Self::Canceled,
            TaskState::Done if state_changed_at < now.saturating_sub(DONE_WINDOW_MS) => {
                return None;
            }
            TaskState::Done => Self::Done,
            TaskState::Failed => Self::FailedOrQuiet,
            TaskState::Planned => Self::Planned,
            TaskState::Waiting => Self::WaitingOnPeople,
            TaskState::Working => Self::Working,
        })
    }
}

impl TryFrom<&str> for TaskGroup {
    type Error = TaskGroupError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::ORDER
            .into_iter()
            .find(|group| group.as_str() == value)
            .ok_or(TaskGroupError)
    }
}
