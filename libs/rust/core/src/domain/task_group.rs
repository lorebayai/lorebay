use std::time::Duration;

use lorebay_messages::{Message, message};
use serde::Serialize;
use thiserror::Error;

use super::TaskState;
use crate::messages;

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

    /// None for a task Done longer than `done_shown_for`.
    pub const fn of(
        state: TaskState,
        state_changed_at: i64,
        now: i64,
        done_shown_for: Duration,
    ) -> Option<Self> {
        Some(match state {
            TaskState::Canceled => Self::Canceled,
            TaskState::Done
                if now.saturating_sub(state_changed_at) as i128
                    > done_shown_for.as_millis() as i128 =>
            {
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

/// A task's group on the web list; display order is WebTaskGroup::ORDER.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WebTaskGroup {
    Done,
    NeedsALook,
    Planned,
    WaitingOnYou,
    Working,
}

#[derive(Debug, Error)]
#[error("{}", self.message().english())]
pub struct WebTaskGroupError;

impl WebTaskGroupError {
    pub const FIELD: &str = "group";

    pub const fn field(&self) -> &'static str {
        Self::FIELD
    }

    /// The field refusal's words.
    pub fn message(&self) -> Message {
        message!(messages, "core-validation-failed-web-task-group")
    }
}

impl WebTaskGroup {
    pub const ORDER: [Self; 5] = [
        Self::WaitingOnYou,
        Self::NeedsALook,
        Self::Working,
        Self::Planned,
        Self::Done,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::NeedsALook => "needs_a_look",
            Self::Planned => "planned",
            Self::WaitingOnYou => "waiting_on_you",
            Self::Working => "working",
        }
    }
}

impl TryFrom<&str> for WebTaskGroup {
    type Error = WebTaskGroupError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        Self::ORDER
            .into_iter()
            .find(|group| group.as_str() == value)
            .ok_or(WebTaskGroupError)
    }
}
