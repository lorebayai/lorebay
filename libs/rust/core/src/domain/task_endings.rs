use std::slice::from_ref;

use lorebay_messages::{Value, message};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, IntoActiveModel};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_departure::bounded_reason_name;
use super::agent_names::agent_name;
use super::id::decode_task_id;
use super::key::{ItemRef, KeyKind, format_key};
use super::live::can_read_live_task;
use super::people::people_names;
use super::request_arrivals::NewArrival;
use super::stored::{require_stored_id, stored_time, wire_time};
use super::task_access::{TaskAccessError, TaskAction};
use super::task_leases::{TASK_FINISHED, TaskFinishDelivery, renew, task_event_with_delivery};
use super::task_passages::check_passages;
use super::task_result_sections::prepare_result_sections;
use super::task_results::{promote_draft_to_done, upsert_draft_result};
use super::task_review::{
    ReviewAskOutcome, ReviewerRef, ask_task_review, direct_delivery_say, no_reviewer_say,
    prelock_review_space, returned_by, validate_reviewer_ref,
};
use super::task_state::{change_state, record_goal_states};
use super::tasks::{settle_task_requests, task_write_response};
use super::{
    CancelTaskInput, ParentTask, TaskError, TaskNote, TaskReason, TaskResultInput, TaskState,
    TaskTarget, TaskTextError, TaskTitle, TaskWrite,
};
use crate::StoredReason;
use crate::entity::space_task as task;
use crate::operation::boxed;
use crate::repository::TaskRepository;
use crate::{
    Caller, TextSanitizer, TextSettings, Write, WriteOperation, check_changed, check_length,
    messages,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TaskEnding {
    Done,
    Failed(TaskFailureInput),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TaskCancelReason {
    Agent {
        code: TaskCancelCode,
        words: TaskReason,
        of: Option<String>,
    },
    Person(TaskReason),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskCancelCode {
    Duplicate,
    NotNeeded,
    Stopped,
    WontDo,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum TaskFailureSource {
    Agent,
    Rule,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFinishInput {
    #[builder(default = None)]
    pub spend: Option<super::SpendInput>,
    #[builder(default = None)]
    pub title: Option<TaskTitle>,
    #[builder(default = None)]
    pub result: Option<TaskResultInput>,
    #[builder(default = None)]
    pub review: Option<bool>,
    #[builder(default = None)]
    pub reviewer: Option<ReviewerRef>,
    pub ending: TaskEnding,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFailureInput {
    pub reason: TaskReason,
    #[builder(default = None)]
    pub tried: Option<TaskNote>,
    #[builder(default = None)]
    pub needs: Option<TaskNote>,
    #[builder(default = None)]
    pub next: Option<TaskNote>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFailure {
    pub reason: String,
    pub reason_code: Option<String>,
    pub reason_values: Option<serde_json::Value>,
    pub source: TaskFailureSource,
    pub tried: Option<String>,
    pub needs: Option<String>,
    pub next: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskCancellation {
    pub code: TaskCancelCode,
    pub words: String,
    pub of: Option<ParentTask>,
}

impl TaskCancelCode {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::NotNeeded => "not_needed",
            Self::Stopped => "stopped",
            Self::WontDo => "wont_do",
        }
    }
}

impl TryFrom<&str> for TaskCancelCode {
    type Error = TaskError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "duplicate" => Ok(Self::Duplicate),
            "not_needed" => Ok(Self::NotNeeded),
            "stopped" => Ok(Self::Stopped),
            "wont_do" => Ok(Self::WontDo),
            _ => Err(TaskError::Validation {
                field: "reason.code",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-cancel-code"),
            }),
        }
    }
}

/// Completes a working or waiting task as `done` or `failed`; repeating bare `done` is a no-op.
pub async fn finish_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: TaskFinishInput,
) -> Result<TaskWrite, TaskError> {
    let (task, _) = finish_task_transition(write, caller, target, input).await?;
    Ok(task)
}

/// Finishes a task and reports whether it made a new transition.
pub async fn finish_task_transition(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: TaskFinishInput,
) -> Result<(TaskWrite, bool), TaskError> {
    validate_finish_input(&input)?;
    write
        .begin_operation(caller, WriteOperation::FinishTask, target.into())
        .await??;
    // Done can ask for review after a return, so take the member locks before the task.
    if matches!(input.ending, TaskEnding::Done) {
        prelock_review_space(write, caller, target).await?;
    }
    let (mut task, goal) = super::task_access::check_task_with_goal(
        write.access(),
        caller,
        target.check(TaskAction::Change),
        &[],
    )
    .await?;
    if input.spend.is_some() {
        super::goals::hold_after_close(write, &goal.iter().map(|g| g.id).collect::<Vec<_>>())
            .await?;
    }
    renew(write, caller, &mut task).await?;
    if task.state == "done"
        && matches!(input.ending, TaskEnding::Done)
        && input.title.is_none()
        && input.result.is_none()
        && input.review.is_none()
        && input.reviewer.is_none()
        && input.spend.is_none()
    {
        write.finish_without_record();
        let response = task_write_response(write, caller, task, Vec::new()).await?;
        return Ok((response, false));
    }
    if !matches!(task.state.as_str(), "working" | "waiting") {
        return Err(TaskAccessError::StateInvalid(task.state).into());
    }
    let mut input = input;
    let pending = super::goals::record_task_spend(
        write,
        caller,
        goal.as_ref(),
        input.spend.take(),
        super::goals::SpendSource::Task,
    )
    .await?;
    let response = boxed(|| finish_active_task(write, caller, task, input)).await?;
    super::goals::finish_task_spend(write, caller, goal.as_ref(), pending).await?;
    Ok((response, true))
}

impl TaskFinishInput {
    pub fn validate(&self) -> Result<(), TaskError> {
        validate_finish_input(self)
    }
}

fn validate_finish_input(input: &TaskFinishInput) -> Result<(), TaskError> {
    if (input.review.is_some() || input.reviewer.is_some())
        && !matches!(input.ending, TaskEnding::Done)
    {
        return Err(TaskError::Validation {
            field: if input.reviewer.is_some() {
                "reviewer"
            } else {
                "review"
            },
            code: "invalid",
            detail: message!(messages, "core-validation-failed-review-done-only"),
        });
    }
    if input.review == Some(false) && input.reviewer.is_some() {
        return Err(TaskError::Validation {
            field: "review",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-review-false-reviewer"),
        });
    }
    if let Some(reviewer) = input.reviewer.as_ref() {
        validate_reviewer_ref(reviewer, false)?;
    }
    Ok(())
}

async fn finish_active_task(
    write: &mut Write<'_>,
    caller: &Caller,
    mut task: task::Model,
    input: TaskFinishInput,
) -> Result<TaskWrite, TaskError> {
    let before_state = task.state.clone();
    let now = write.now_millis()?;
    let mut sanitizer = TextSanitizer::new();
    let key = format_key(KeyKind::Task, task.number);
    if let Some(title) = input.title {
        apply_title(
            caller,
            &mut task,
            title,
            (
                &key,
                &mut sanitizer,
                write.state().settings().core.texts.title,
            ),
        )?;
    }
    let has_result = input.result.is_some();
    if let Some(result) = input.result {
        apply_result(
            write.transaction(),
            caller,
            &mut task,
            result,
            (
                &key,
                now,
                &mut sanitizer,
                &write.state().settings().core.texts,
            ),
        )
        .await?;
    }
    let version = apply_ending(
        write,
        caller,
        &mut task,
        input.ending,
        (&key, now, &mut sanitizer),
    )
    .await?;
    let review = FinishReview::prepare(write, &task, version, input.review, input.reviewer).await?;
    let task = TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .update(task.into_active_model().reset_all())
        .await?;
    record_goal_states(write.transaction(), from_ref(&task), task.state_changed_at).await?;
    let task = settle_task_requests(write, caller, task, has_result).await?;
    boxed(|| finish_review_and_events(write, caller, task, (before_state, now, sanitizer), review))
        .await
}

struct FinishReview {
    version: Option<Uuid>,
    requested: bool,
    reviewer: Option<ReviewerRef>,
    returner: Option<Uuid>,
}

impl FinishReview {
    async fn prepare(
        write: &Write<'_>,
        task: &task::Model,
        version: Option<Uuid>,
        review: Option<bool>,
        reviewer: Option<ReviewerRef>,
    ) -> Result<Self, TaskError> {
        let returner = if version.is_some() {
            returned_by(write.transaction(), task).await?
        } else {
            None
        };
        Ok(Self {
            version,
            requested: returner.is_some() || review == Some(true) || reviewer.is_some(),
            reviewer,
            returner,
        })
    }
}

async fn finish_review_and_events(
    write: &mut Write<'_>,
    caller: &Caller,
    task: task::Model,
    (before_state, now, sanitizer): (String, i64, TextSanitizer),
    FinishReview {
        version,
        requested,
        reviewer,
        returner,
    }: FinishReview,
) -> Result<TaskWrite, TaskError> {
    let (delivery, (say, address), reviewer_note, review_request) =
        if version.is_some() && requested {
            open_finish_review(write, caller, (&task, reviewer.as_ref(), returner), now).await?
        } else {
            (TaskFinishDelivery::WithoutReview, (None, None), None, None)
        };
    task_event_with_delivery(
        write,
        &caller.tenant_id,
        &task,
        (TASK_FINISHED, &before_state, delivery, version),
        now,
    )?;
    if version.is_some()
        && let Some(goal_id) = task.goal_id
        && let Some(pursuit) =
            super::goals::current_plan_pursuer(write.transaction(), goal_id, task.id).await?
        && caller.agent_id() != Some(pursuit.agent_id)
    {
        let arrival = NewArrival::plan_result(
            (task.space_id, pursuit.agent_id),
            task.id,
            require_stored_id(caller.person_id())?,
            task.state_changed_at,
        );
        write.queue_arrival(task.tenant_id, arrival);
    }
    let mut written = task_write_response(write, caller, task, sanitizer.into_removals()).await?;
    let task = &written.read.task;
    written.say = match delivery {
        TaskFinishDelivery::NoReviewerYet => {
            no_reviewer_say(write, caller, &task.key, &task.person).await?
        }
        TaskFinishDelivery::WithoutReview
            if version.is_some() && task.planner.is_none() && task.planner_agent_id.is_none() =>
        {
            Some(direct_delivery_say(&task.key, &task.person))
        }
        _ => say,
    };
    written.reviewer_note = reviewer_note;
    written.address = address;
    written.review_request = review_request;
    Ok(written)
}

async fn open_finish_review(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, reviewer, returner): (&task::Model, Option<&ReviewerRef>, Option<Uuid>),
    now: i64,
) -> Result<
    (
        TaskFinishDelivery,
        (Option<String>, Option<String>),
        Option<String>,
        Option<Uuid>,
    ),
    TaskError,
> {
    let (outcome, reviewer_note) = ask_task_review(
        write,
        caller,
        (task, reviewer, returner),
        WriteOperation::FinishTask,
        now,
    )
    .await?;
    let (delivery, review_request) = match &outcome {
        ReviewAskOutcome::Opened { request, .. } => {
            (TaskFinishDelivery::OpenedResult, Some(request.id))
        }
        ReviewAskOutcome::NoReviewerYet => (TaskFinishDelivery::NoReviewerYet, None),
    };
    Ok((
        delivery,
        outcome.into_words(),
        reviewer_note,
        review_request,
    ))
}

async fn apply_ending(
    write: &Write<'_>,
    caller: &Caller,
    task: &mut task::Model,
    ending: TaskEnding,
    (key, now, sanitizer): (&str, i64, &mut TextSanitizer),
) -> Result<Option<Uuid>, TaskError> {
    match ending {
        TaskEnding::Done => {
            if task.result_headline.is_none() {
                return Err(TaskError::Validation {
                    field: "result.headline",
                    code: "required",
                    detail: message!(messages, "core-validation-failed-result-headline-required"),
                });
            }
            change_state(task, TaskState::Done, None, caller, now)?;
            task.result_version = task
                .result_version
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("Result version overflow"))?;
            Ok(Some(
                promote_draft_to_done(write.transaction(), caller, task).await?,
            ))
        }
        TaskEnding::Failed(failure) => {
            let reason = apply_failure(
                task,
                failure,
                key,
                sanitizer,
                &write.state().settings().core.texts,
            )?;
            change_state(
                task,
                TaskState::Failed,
                Some(StoredReason::Words(reason)),
                caller,
                now,
            )?;
            Ok(None)
        }
    }
}

pub(super) fn apply_title(
    caller: &Caller,
    task: &mut task::Model,
    title: TaskTitle,
    (key, sanitizer, limit): (&str, &mut TextSanitizer, usize),
) -> Result<(), TaskError> {
    let mut title = String::from(title);
    sanitizer.clean(&mut title, &format!("{key}'s title"));
    check_changed(&title, Some(&task.title), limit).map_err(|length| TaskError::Text {
        field: "title",
        error: TaskTextError::TooLong(length),
    })?;
    let next = String::from(TaskTitle::try_from(title).map_err(|error| TaskError::Text {
        field: "title",
        error,
    })?);
    if next != task.title {
        task.title = next;
        task.title_person_id = Some(require_stored_id(&caller.person_id)?);
        task.title_agent_id = caller.agent_id();
    }
    Ok(())
}

pub(super) async fn apply_result(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &mut task::Model,
    result: TaskResultInput,
    (key, now, sanitizer, limits): (&str, i64, &mut TextSanitizer, &TextSettings),
) -> Result<(), TaskError> {
    let prepared = prepare_result_sections(key, result, sanitizer)?;
    let passage_file_ids = check_passages(transaction, task, &prepared.open).await?;
    task.result_headline = prepared.headline.clone();
    upsert_draft_result(
        transaction,
        caller,
        task,
        (prepared, passage_file_ids, limits),
        now,
    )
    .await?;
    bump_result_revision(task, now)?;
    Ok(())
}

fn bump_result_revision(task: &mut task::Model, now: i64) -> Result<(), TaskError> {
    task.result_revision = task
        .result_revision
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("Result revision overflow"))?;
    let changed_at = stored_time(now.max(wire_time(task.last_activity_at)))?;
    task.result_changed_at = Some(changed_at);
    task.last_activity_at = changed_at;
    Ok(())
}

pub(super) fn clean_task_text<T: TryFrom<String, Error = TaskTextError>>(
    mut text: String,
    location: &str,
    field: &'static str,
    sanitizer: &mut TextSanitizer,
    limit: usize,
) -> Result<T, TaskError> {
    sanitizer.clean(&mut text, location);
    check_length(&text, limit).map_err(|length| TaskError::Text {
        field,
        error: TaskTextError::TooLong(length),
    })?;
    T::try_from(text).map_err(|error| TaskError::Text { field, error })
}

pub(super) fn validate_cancel_input(
    caller: &Caller,
    input: &CancelTaskInput,
) -> Result<(), TaskError> {
    match (caller.is_agent(), &input.reason) {
        (true, TaskCancelReason::Agent { code, of, .. }) => {
            if *code == TaskCancelCode::Duplicate && of.is_none() {
                return Err(TaskError::Validation {
                    field: "reason.of",
                    code: "required",
                    detail: message!(messages, "core-validation-failed-other-task"),
                });
            }
            if *code != TaskCancelCode::Duplicate && of.is_some() {
                return Err(TaskError::Validation {
                    field: "reason.of",
                    code: "invalid",
                    detail: message!(messages, "core-validation-failed-cancel-duplicate-only"),
                });
            }
            Ok(())
        }
        (true, TaskCancelReason::Person(_)) => Err(TaskError::Validation {
            field: "reason",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-agent-cancel-reason"),
        }),
        (false, TaskCancelReason::Person(_)) if input.side_effects.is_some() => {
            Err(TaskError::Validation {
                field: "side_effects",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-people-side-effects"),
            })
        }
        (false, TaskCancelReason::Person(_)) => Ok(()),
        (false, TaskCancelReason::Agent { .. }) => Err(TaskError::Validation {
            field: "reason",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-person-cancel-reason"),
        }),
    }
}

pub(super) async fn apply_cancel(
    write: &Write<'_>,
    caller: &Caller,
    path_space: Option<&str>,
    row: &mut task::Model,
    (reason, side_effects, cleaner): (TaskCancelReason, Option<TaskNote>, &mut TextSanitizer),
) -> Result<StoredReason, TaskError> {
    let key = format_key(KeyKind::Task, row.number);
    match reason {
        TaskCancelReason::Agent { code, words, of } => {
            let words: TaskReason = clean_task_text(
                words.into(),
                &format!("{key}'s cancel reason"),
                "reason.words",
                cleaner,
                write.state().settings().core.texts.reason,
            )?;
            let side_effects = side_effects
                .map(|note| {
                    clean_task_text::<TaskNote>(
                        note.into(),
                        &format!("{key}'s side effects"),
                        "side_effects",
                        cleaner,
                        write.state().settings().core.texts.note,
                    )
                })
                .transpose()?;
            let duplicate = match (code, of.as_deref()) {
                (TaskCancelCode::Duplicate, Some(reference)) => {
                    Some(resolve_cancel_of((write, caller), row, path_space, reference).await?)
                }
                _ => None,
            };
            let phrase = cancel_phrase(
                write.transaction(),
                caller,
                (row, write.state().settings().core.texts.reason),
                code,
                duplicate.as_ref().map(|target| target.number),
            )
            .await?;
            row.cancel_code = Some(code.as_str().to_owned());
            row.cancel_words = Some(words.into());
            row.cancel_of = duplicate.map(|target| target.id);
            row.side_effects = side_effects.map(String::from);
            Ok(phrase)
        }
        TaskCancelReason::Person(words) => {
            let words: TaskReason = clean_task_text(
                words.into(),
                &format!("{key}'s cancel reason"),
                "reason",
                cleaner,
                write.state().settings().core.texts.reason,
            )?;
            row.cancel_code = None;
            row.cancel_words = None;
            row.cancel_of = None;
            row.side_effects = None;
            Ok(StoredReason::Words(words.into()))
        }
    }
}

fn apply_failure(
    task: &mut task::Model,
    failure: TaskFailureInput,
    key: &str,
    sanitizer: &mut TextSanitizer,
    limits: &TextSettings,
) -> Result<String, TaskError> {
    let reason: TaskReason = clean_task_text(
        failure.reason.into(),
        &format!("{key}'s failure reason"),
        "reason",
        sanitizer,
        limits.reason,
    )?;
    task.failure_tried = clean_optional_note(failure.tried, key, "tried", sanitizer, limits.note)?;
    task.failure_needs = clean_optional_note(failure.needs, key, "needs", sanitizer, limits.note)?;
    task.failure_next = clean_optional_note(failure.next, key, "next", sanitizer, limits.note)?;
    Ok(reason.into())
}

fn clean_optional_note(
    note: Option<TaskNote>,
    key: &str,
    field: &'static str,
    sanitizer: &mut TextSanitizer,
    limit: usize,
) -> Result<Option<String>, TaskError> {
    let note = note
        .map(|value| {
            clean_task_text::<TaskNote>(
                value.into(),
                &format!("{key}'s failure {field}"),
                field,
                sanitizer,
                limit,
            )
        })
        .transpose()?;
    Ok(note.map(String::from))
}

async fn resolve_cancel_of(
    (write, caller): (&Write<'_>, &Caller),
    task: &task::Model,
    path_space: Option<&str>,
    reference: &str,
) -> Result<task::Model, TaskError> {
    resolve_duplicate_task((write, caller), task, path_space, reference, "reason.of").await
}

pub(super) async fn resolve_duplicate_task(
    (write, caller): (&Write<'_>, &Caller),
    task: &task::Model,
    path_space: Option<&str>,
    reference: &str,
    field: &'static str,
) -> Result<task::Model, TaskError> {
    let repo = TaskRepository::builder()
        .connection(write.transaction())
        .build();
    let space = task.space_id.to_string();
    let found = match ItemRef::parse(KeyKind::Task, reference) {
        ItemRef::Key(number) if path_space.is_some() => repo.by_number(&space, number).await?,
        ItemRef::Key(_) => None,
        ItemRef::Id(id) => match decode_task_id(id) {
            Some(random_id) => repo
                .by_random_ids(&space, &[random_id])
                .await?
                .into_iter()
                .next(),
            None => None,
        },
    };
    let Some(candidate) = found.filter(|candidate| candidate.id != task.id) else {
        return Err(invalid_duplicate_task(field));
    };
    if !can_read_live_task(write.state(), write.handle(), caller, &candidate).await? {
        return Err(invalid_duplicate_task(field));
    }
    Ok(candidate)
}

fn invalid_duplicate_task(field: &'static str) -> TaskError {
    TaskError::Validation {
        field,
        code: "invalid",
        detail: message!(messages, "core-validation-failed-other-task"),
    }
}

fn invalid_duplicate_of() -> TaskError {
    invalid_duplicate_task("reason.of")
}

async fn cancel_phrase(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (row, limit): (&task::Model, usize),
    code: TaskCancelCode,
    duplicate_of: Option<i64>,
) -> Result<StoredReason, TaskError> {
    match code {
        TaskCancelCode::NotNeeded => Ok(StoredReason::coded(
            "work_end.not_needed",
            message!(messages, "work-end-not-needed"),
        )),
        TaskCancelCode::Duplicate => Ok(StoredReason::coded(
            "work_end.duplicate",
            message!(
                messages,
                "work-end-duplicate",
                task = Value::Text(format_key(
                    KeyKind::Task,
                    duplicate_of.ok_or_else(invalid_duplicate_of)?
                ))
            ),
        )),
        TaskCancelCode::WontDo => {
            let agent_id = require_stored_id(caller.agent()?)?;
            let names = super::agent_names::stored_agent_names(
                transaction,
                &caller.tenant_id,
                &[row.space_id],
            )
            .await?;
            let name = agent_name(&names, agent_id)?;
            let suffix = " won't do this";
            let bounded = bounded_reason_name(&name, limit - suffix.len());
            Ok(StoredReason::coded(
                "work_end.wont_do",
                message!(messages, "work-end-wont-do", agent = Value::Text(bounded)),
            ))
        }
        TaskCancelCode::Stopped => {
            let mut names =
                people_names(transaction, &caller.tenant_id, from_ref(&caller.person_id)).await?;
            let name = names
                .remove(&caller.person_id)
                .ok_or_else(|| DbErr::Type("Missing caller person name".into()))?;
            let prefix = "stopped by ";
            let bounded = bounded_reason_name(&name, limit - prefix.len());
            Ok(StoredReason::coded(
                "work_end.stopped",
                message!(messages, "work-end-stopped", name = Value::Text(bounded)),
            ))
        }
    }
}
