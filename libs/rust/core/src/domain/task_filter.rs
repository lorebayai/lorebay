use crate::{OverLimit, TaskTextError};
use lorebay_messages::{Message, message};
use lorebay_types::sha256_hex;
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::{TaskKeyword, TaskState};
use crate::messages;
use crate::repository::GoalFilter;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TaskFilterError {
    #[error("{}", self.message().english())]
    ClaimableConflict,
    #[error("{}", self.message().english())]
    KeywordTooLong(OverLimit),
    #[error("{}", self.message().english())]
    NulByte(&'static str),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFilters {
    pub person: Option<String>,
    pub agent: Option<String>,
    pub state: Option<TaskState>,
    pub own: bool,
    #[builder(default = false)]
    pub claimable: bool,
    pub keyword: Option<TaskKeyword>,
    #[builder(default = None)]
    pub goal: Option<String>,
}

impl TaskFilterError {
    pub fn field(&self) -> &'static str {
        match self {
            Self::ClaimableConflict => "claimable",
            Self::KeywordTooLong(_) => "keyword",
            Self::NulByte(field) => field,
        }
    }

    /// The field refusal's words.
    pub fn message(&self) -> Message {
        match self {
            Self::KeywordTooLong(length) => TaskTextError::TooLong(*length).message(),
            Self::ClaimableConflict => {
                message!(messages, "core-validation-failed-task-claimable-conflict")
            }
            Self::NulByte(_) => message!(messages, "core-validation-failed-nul-byte"),
        }
    }
}

impl TaskFilters {
    pub fn validate(&self) -> Result<(), TaskFilterError> {
        for (field, value) in [
            ("person", &self.person),
            ("agent", &self.agent),
            ("goal", &self.goal),
        ] {
            if let Some(value) = value {
                super::reject_nul(value, || TaskFilterError::NulByte(field))?;
            }
        }
        if self.claimable && (self.person.is_some() || self.agent.is_some() || self.state.is_some())
        {
            return Err(TaskFilterError::ClaimableConflict);
        }
        Ok(())
    }

    pub(super) fn cursor_version(&self, space: &str) -> Result<String, serde_json::Error> {
        self.hash_cursor(space, self.person.as_deref(), self.goal.clone())
    }

    pub(super) fn cursor_version_for_ids(
        &self,
        space: &str,
        person_id: Option<&str>,
        goal: Option<GoalFilter>,
    ) -> Result<String, serde_json::Error> {
        let goal_key = goal.map(|g| match g {
            GoalFilter::Goal(id) => id.to_string(),
            GoalFilter::Unfiled => "unfiled".to_owned(),
            GoalFilter::None => "none".to_owned(),
        });
        self.hash_cursor(space, person_id, goal_key)
    }

    fn hash_cursor(
        &self,
        space: &str,
        person: Option<&str>,
        goal: Option<String>,
    ) -> Result<String, serde_json::Error> {
        let scope = serde_json::to_string(&(
            "own",
            space,
            person,
            &self.agent,
            self.state.map(TaskState::as_str),
            self.own,
            self.claimable,
            self.keyword.as_ref().map(TaskKeyword::as_str),
            goal,
        ))?;
        Ok(format!("tasks:{}", sha256_hex(&scope)))
    }
}
