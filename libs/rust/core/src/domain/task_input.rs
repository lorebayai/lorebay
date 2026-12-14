use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

pub const KEYWORD_MAX_CHARACTERS: usize = 200;
pub const CHECKPOINT_HEADLINE_MAX_CHARACTERS: usize = 200;
pub const CHECKPOINT_MAX_CHARACTERS: usize = 10_000;
pub const RESULT_MAX_CHARACTERS: usize = 100_000;
pub const TITLE_MAX_CHARACTERS: usize = 200;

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

#[derive(Clone, Debug)]
pub struct TaskTitle {
    value: String,
}

#[derive(Clone, Debug)]
pub struct TaskResult {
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

impl TryFrom<String> for TaskResult {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        super::reject_nul(&value, || TaskTextError::NulByte)?;
        if value.chars().count() > RESULT_MAX_CHARACTERS {
            return Err(TaskTextError::TooLong(RESULT_MAX_CHARACTERS));
        }
        Ok(Self { value })
    }
}

impl From<TaskResult> for String {
    fn from(result: TaskResult) -> Self {
        result.value
    }
}

impl TryFrom<String> for CheckpointHeadline {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        validate_text(&value, CHECKPOINT_HEADLINE_MAX_CHARACTERS)?;
        if value.contains(['\r', '\n']) {
            return Err(TaskTextError::Newline);
        }
        Ok(Self { value })
    }
}

impl From<CheckpointHeadline> for String {
    fn from(checkpoint: CheckpointHeadline) -> Self {
        checkpoint.value
    }
}

impl TryFrom<String> for CheckpointBody {
    type Error = TaskTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        super::reject_nul(&value, || TaskTextError::NulByte)?;
        if value.chars().count() > CHECKPOINT_MAX_CHARACTERS {
            return Err(TaskTextError::TooLong(CHECKPOINT_MAX_CHARACTERS));
        }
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
