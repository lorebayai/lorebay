use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::{TaskError, VerifiedItem};

pub const KEYWORD_MAX_CHARACTERS: usize = 200;
pub const CHECKPOINT_HEADLINE_MAX_CHARACTERS: usize = 200;
pub const CHECKPOINT_MAX_CHARACTERS: usize = 20_000;
pub const RESULT_HEADLINE_MAX_CHARACTERS: usize = 200;
pub const RESULT_MAX_CHARACTERS: usize = 100_000;
pub const TASK_NOTE_MAX_CHARACTERS: usize = 20_000;
pub const TASK_REASON_MAX_CHARACTERS: usize = 2_000;
pub const TITLE_MAX_CHARACTERS: usize = 200;
pub const VERIFIED_SECTION_MAX_CHARACTERS: usize = 20_000;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TaskTextError {
    #[error("Must not be empty.")]
    Empty,
    #[error("Must be a single line.")]
    Newline,
    #[error("Must not contain NUL bytes.")]
    NulByte,
    #[error("Must be at most {0} characters.")]
    TooLong(usize),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskTitle {
    value: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct TaskResult {
    headline: Option<String>,
    body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    verified: Option<Vec<VerifiedItem>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    verified_count: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskReason {
    value: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskNote {
    value: String,
}

#[derive(Clone, Debug)]
pub struct CheckpointHeadline {
    value: String,
}

#[derive(Clone, Debug)]
pub struct CheckpointBody {
    value: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct CheckpointSteps {
    done: i64,
    of: i64,
}

#[derive(Debug, Error)]
#[error("Steps must satisfy 0 <= done <= of and of >= 1.")]
pub struct CheckpointStepsError;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewCheckpoint {
    pub headline: CheckpointHeadline,
    pub body: Option<CheckpointBody>,
    pub steps: Option<CheckpointSteps>,
}

#[derive(Clone, Debug)]
pub struct TaskKeyword {
    value: String,
}

impl TryFrom<String> for TaskTitle {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_text(&value, TITLE_MAX_CHARACTERS)?;
        Ok(Self { value })
    }
}

impl From<TaskTitle> for String {
    fn from(title: TaskTitle) -> Self {
        title.value
    }
}

impl TaskResult {
    /// Builds a task result from an optional headline and optional body; `(None, None)` fails at `result`.
    pub fn try_new(headline: Option<String>, body: Option<String>) -> Result<Self, TaskError> {
        if headline.is_none() && body.is_none() {
            return Err(TaskError::Validation {
                field: "result",
                code: "required",
                detail: "Provide a result headline or body.".into(),
            });
        }
        if let Some(headline) = &headline {
            validate_one_line(headline, RESULT_HEADLINE_MAX_CHARACTERS).map_err(|error| {
                TaskError::Text {
                    field: "result.headline",
                    error,
                }
            })?;
        }
        let body = body.unwrap_or_default();
        super::reject_nul(&body, || TaskTextError::NulByte).map_err(|error| TaskError::Text {
            field: "result.body",
            error,
        })?;
        if body.chars().count() > RESULT_MAX_CHARACTERS {
            return Err(TaskError::Text {
                field: "result.body",
                error: TaskTextError::TooLong(RESULT_MAX_CHARACTERS),
            });
        }
        Ok(Self {
            headline,
            body,
            verified: None,
            verified_count: None,
        })
    }

    pub fn headline(&self) -> Option<&str> {
        self.headline.as_deref()
    }

    pub fn body(&self) -> &str {
        &self.body
    }

    pub fn verified(&self) -> Option<&[VerifiedItem]> {
        self.verified.as_deref()
    }

    pub fn verified_count(&self) -> Option<&str> {
        self.verified_count.as_deref()
    }

    pub(super) fn from_stored(headline: Option<String>, body: String) -> Self {
        Self {
            headline,
            body,
            verified: None,
            verified_count: None,
        }
    }

    pub(super) fn set_verified(
        &mut self,
        verified: Vec<VerifiedItem>,
        verified_count: Option<String>,
    ) {
        self.verified = Some(verified);
        self.verified_count = verified_count;
    }

    pub(super) fn into_parts(self) -> (Option<String>, String) {
        (self.headline, self.body)
    }
}

impl TaskReason {
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

impl TryFrom<String> for TaskReason {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_one_line(&value, TASK_REASON_MAX_CHARACTERS)?;
        Ok(Self { value })
    }
}

impl From<TaskReason> for String {
    fn from(reason: TaskReason) -> Self {
        reason.value
    }
}

impl TaskNote {
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

impl TryFrom<String> for TaskNote {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_text(&value, TASK_NOTE_MAX_CHARACTERS)?;
        Ok(Self { value })
    }
}

impl From<TaskNote> for String {
    fn from(note: TaskNote) -> Self {
        note.value
    }
}

impl TryFrom<String> for CheckpointHeadline {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_one_line(&value, CHECKPOINT_HEADLINE_MAX_CHARACTERS)?;
        Ok(Self { value })
    }
}

impl From<CheckpointHeadline> for String {
    fn from(checkpoint: CheckpointHeadline) -> Self {
        checkpoint.value
    }
}

impl CheckpointBody {
    pub(crate) fn as_str(&self) -> &str {
        &self.value
    }
}

impl TryFrom<String> for CheckpointBody {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        super::reject_nul(&value, || TaskTextError::NulByte)?;
        Ok(Self { value })
    }
}

impl From<CheckpointBody> for String {
    fn from(body: CheckpointBody) -> Self {
        body.value
    }
}

impl CheckpointSteps {
    pub fn try_new(done: i64, of: i64) -> Result<Self, CheckpointStepsError> {
        if done < 0 || of < 1 || done > of {
            return Err(CheckpointStepsError);
        }
        Ok(Self { done, of })
    }

    pub const fn done(&self) -> i64 {
        self.done
    }

    pub const fn of(&self) -> i64 {
        self.of
    }
}

impl TaskKeyword {
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

impl TryFrom<String> for TaskKeyword {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_text(&value, KEYWORD_MAX_CHARACTERS)?;
        Ok(Self { value })
    }
}

fn validate_one_line(value: &str, maximum: usize) -> Result<(), TaskTextError> {
    validate_text(value, maximum)?;
    if value.contains(['\r', '\n']) {
        return Err(TaskTextError::Newline);
    }
    Ok(())
}

fn validate_text(value: &str, maximum: usize) -> Result<(), TaskTextError> {
    super::reject_nul(value, || TaskTextError::NulByte)?;
    if value.trim().is_empty() {
        return Err(TaskTextError::Empty);
    }
    if value.chars().count() > maximum {
        return Err(TaskTextError::TooLong(maximum));
    }
    Ok(())
}
