use lorebay_messages::{Message, Value, message};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use super::{
    DecisionInput, DecisionItem, NotePassageInput, OpenNote, OpenNoteInput, OpenNoteKind,
    ResultConfidence, ResultDeliverable, ResultSection, TaskError, VerifiedItem, VerifiedItemInput,
    empty_sections_for, validate_nonempty_no_nul,
};
use crate::messages;

pub const KEYWORD_MAX_CHARACTERS: usize = 200;
pub const CHECKPOINT_HEADLINE_MAX_CHARACTERS: usize = 200;
pub const CHECKPOINT_MAX_CHARACTERS: usize = 20_000;
pub const RESULT_HEADLINE_MAX_CHARACTERS: usize = 200;
pub const TASK_NOTE_MAX_CHARACTERS: usize = 20_000;
pub const TASK_REASON_MAX_CHARACTERS: usize = 2_000;
pub const TITLE_MAX_CHARACTERS: usize = 200;

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TaskTextError {
    #[error("{}", self.message().english())]
    Empty,
    #[error("{}", self.message().english())]
    Newline,
    #[error("{}", self.message().english())]
    NulByte,
    #[error("{}", self.message().english())]
    TooLong(usize),
}

impl TaskTextError {
    /// The field refusal's words.
    pub fn message(&self) -> Message {
        match self {
            Self::Empty => message!(messages, "core-validation-failed-empty"),
            Self::Newline => message!(messages, "core-validation-failed-single-line"),
            Self::NulByte => message!(messages, "core-validation-failed-nul-byte"),
            Self::TooLong(max) => message!(
                messages,
                "core-validation-failed-too-many-chars",
                max = Value::Count(i64::try_from(*max).unwrap_or(i64::MAX))
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskTitle {
    value: String,
}

#[derive(Clone, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskResultDraft {
    #[builder(default = None)]
    pub headline: Option<String>,
    #[builder(default = Vec::new())]
    pub decisions: Vec<DecisionInput>,
    #[builder(default = Vec::new())]
    pub verified: Vec<VerifiedItemInput>,
    #[builder(default = Vec::new())]
    pub open: Vec<OpenNoteInput>,
    #[builder(default = None)]
    pub next: Option<String>,
    #[builder(default = None)]
    pub confidence: Option<ResultConfidence>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TaskResultInput {
    headline: Option<String>,
    decisions: Vec<DecisionInput>,
    verified: Vec<VerifiedItemInput>,
    open: Vec<OpenNoteInput>,
    next: Option<String>,
    confidence: Option<ResultConfidence>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskResult {
    pub headline: Option<String>,
    pub deliverables: Vec<ResultDeliverable>,
    pub decisions: Vec<DecisionItem>,
    pub verified: Vec<VerifiedItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified_count: Option<String>,
    pub open: Vec<OpenNote>,
    pub next: Option<String>,
    pub confidence: Option<ResultConfidence>,
    pub empty_sections: Vec<ResultSection>,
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
#[error("{}", self.message().english())]
pub struct CheckpointStepsError;

impl CheckpointStepsError {
    /// The field refusal's words.
    pub fn message(&self) -> Message {
        message!(messages, "core-validation-failed-checkpoint-steps")
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewCheckpoint {
    #[builder(default = None)]
    pub spend: Option<super::SpendInput>,
    pub headline: CheckpointHeadline,
    pub body: Option<CheckpointBody>,
    pub steps: Option<CheckpointSteps>,
    #[builder(default = None)]
    pub result: Option<TaskResultInput>,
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

impl TaskResultInput {
    /// Builds a validated task result input; an empty input across all writable sections fails at `result`.
    pub fn try_new(draft: TaskResultDraft) -> Result<Self, TaskError> {
        if draft.headline.is_none()
            && draft.decisions.is_empty()
            && draft.verified.is_empty()
            && draft.open.is_empty()
            && draft.next.is_none()
            && draft.confidence.is_none()
        {
            return Err(TaskError::Validation {
                field: "result",
                code: "required",
                detail: message!(messages, "core-validation-failed-result-section-required"),
            });
        }
        if let Some(headline) = &draft.headline {
            validate_one_line(headline, RESULT_HEADLINE_MAX_CHARACTERS).map_err(|error| {
                TaskError::Text {
                    field: "result.headline",
                    error,
                }
            })?;
        }
        validate_draft_items(&draft)?;
        if let Some(next) = &draft.next {
            validate_nonempty_no_nul(next, "result.next")?;
        }
        if let Some(confidence) = &draft.confidence {
            validate_nonempty_no_nul(&confidence.reason, "result.confidence")?;
        }
        Ok(Self {
            headline: draft.headline,
            decisions: draft.decisions,
            verified: draft.verified,
            open: draft.open,
            next: draft.next,
            confidence: draft.confidence,
        })
    }

    pub fn headline(&self) -> Option<&str> {
        self.headline.as_deref()
    }

    pub(super) fn open(&self) -> &[OpenNoteInput] {
        &self.open
    }

    pub(super) fn open_mut(&mut self) -> &mut [OpenNoteInput] {
        &mut self.open
    }

    /// Whether any open note carries a quote-only passage to look up.
    pub fn needs_passage_lookup(&self) -> bool {
        self.open.iter().any(|note| {
            note.passage.as_ref().is_some_and(|passage| {
                passage.version.is_none() && passage.start.is_none() && passage.end.is_none()
            })
        })
    }

    pub(super) fn into_draft(self) -> TaskResultDraft {
        TaskResultDraft {
            headline: self.headline,
            decisions: self.decisions,
            verified: self.verified,
            open: self.open,
            next: self.next,
            confidence: self.confidence,
        }
    }
}

impl TaskResult {
    pub(super) fn with_empty_sections(mut self) -> Self {
        self.empty_sections = empty_sections_for(&self);
        self
    }
}

fn validate_draft_items(draft: &TaskResultDraft) -> Result<(), TaskError> {
    for decision in &draft.decisions {
        validate_nonempty_no_nul(&decision.choice, "result.decisions")?;
        for optional in [
            decision.reason.as_deref(),
            decision.alternatives_ruled_out.as_deref(),
            decision.dead_ends.as_deref(),
        ]
        .into_iter()
        .flatten()
        {
            validate_nonempty_no_nul(optional, "result.decisions")?;
        }
    }
    for item in &draft.verified {
        validate_nonempty_no_nul(&item.what, "result.verified")?;
        if let Some(evidence) = &item.evidence {
            validate_nonempty_no_nul(evidence, "result.verified")?;
        }
    }
    for note in &draft.open {
        validate_nonempty_no_nul(&note.text, "result.open")?;
        if let Some(if_happens) = &note.if_happens {
            if note.kind != OpenNoteKind::WatchFor {
                return Err(TaskError::Validation {
                    field: "result.open",
                    code: "invalid",
                    detail: message!(messages, "core-validation-failed-if-happens-watch-for"),
                });
            }
            validate_nonempty_no_nul(if_happens, "result.open")?;
        }
        if let Some(passage) = &note.passage {
            validate_note_passage(note, passage)?;
        }
    }
    Ok(())
}

fn validate_note_passage(
    note: &OpenNoteInput,
    passage: &NotePassageInput,
) -> Result<(), TaskError> {
    if note.kind == OpenNoteKind::WatchFor {
        return Err(TaskError::Validation {
            field: "result.open",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-passage-notes-only"),
        });
    }
    if passage.version.is_some_and(|version| version < 1) {
        return Err(TaskError::Validation {
            field: "result.open",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-passage-min"),
        });
    }
    match (passage.start, passage.end) {
        (Some(start), Some(end)) if start < 1 || end < 1 => {
            return Err(TaskError::Validation {
                field: "result.open",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-passage-min"),
            });
        }
        (Some(start), Some(end)) if start > end => {
            return Err(TaskError::Validation {
                field: "result.open",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-passage-line-order"),
            });
        }
        (Some(_), Some(_)) | (None, None) => {}
        _ => {
            return Err(TaskError::Validation {
                field: "result.open",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-passage-lines-both"),
            });
        }
    }
    if passage.version.is_some() != passage.start.is_some() {
        return Err(TaskError::Validation {
            field: "result.open",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-passage-version-and-lines"),
        });
    }
    validate_nonempty_no_nul(&passage.file, "result.open")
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

pub(super) fn validate_one_line(value: &str, maximum: usize) -> Result<(), TaskTextError> {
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
