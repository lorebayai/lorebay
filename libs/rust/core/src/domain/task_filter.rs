use lorebay_types::sha256_hex;
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::{TaskKeyword, TaskState};

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TaskFilterError {
    #[error("Claimable tasks cannot be combined with person, agent or state.")]
    ClaimableConflict,
    #[error("Must not contain NUL bytes.")]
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
            Self::NulByte(field) => field,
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
        let scope = serde_json::to_string(&(
            "own",
            space,
            &self.person,
            &self.agent,
            self.state.map(TaskState::as_str),
            self.own,
            self.claimable,
            self.keyword.as_ref().map(TaskKeyword::as_str),
            &self.goal,
        ))?;
        Ok(format!("tasks:{}", sha256_hex(&scope)))
    }
}
