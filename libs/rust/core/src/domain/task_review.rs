use std::collections::{BTreeMap, HashMap, HashSet};
use std::slice::from_ref;

use lorebay_messages::{Value, message};
use lorebay_types::Secret;
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::PersonRequestError;
use super::agent_names::{agent_name, agent_names_for_caller, former_person_name};
use super::id::{encode_task_id, primary_key};
use super::key::{ItemRef, KeyKind, format_key};
use super::people::{people_names, person_by_username};
use super::person_request_events::request_event_metadata;
use super::person_requests::{PersonRequest, person_request_result};
use super::request_ask::{answers_shared_channel, next_identifiers, waiting_words};
use super::request_routing::next_leads_excluding;
use super::space_access::{SpaceAccessError, tenant_space};
use super::stored::{require_stored_id, stored_id, stored_time};
use super::task_access::{TaskAccessError, TaskAction, check_task, resolve_task};
use super::task_verdicts::already_decided_error;
use super::tasks::{Task, TaskError, TaskTarget, readable_task};
use crate::entity::{
    member, space_person_request, space_task, space_task_result, space_task_verdict,
};
use crate::events::REQUEST_CREATED;
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRequestRepository, TaskResultRepository, TaskVerdictRepository,
};
use crate::{
    AgentIdentity, CallTarget, Caller, EventKind, LibrarySettings, LibraryState, RequestWordClass,
    TargetKind, Write, WriteOperation, lock_tenant_for_write, messages,
};

pub const TASK_REVIEW_ASKED: EventKind = EventKind {
    name: "task.review_asked",
    version: 1,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskReviewState {
    Accepted,
    ChangesRequested,
    Declined,
    Unreviewed,
}

impl TaskReviewState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::ChangesRequested => "changes_requested",
            Self::Declined => "declined",
            Self::Unreviewed => "unreviewed",
        }
    }

    pub const fn group_words(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::ChangesRequested => "returned",
            Self::Declined => "declined",
            Self::Unreviewed => "to review",
        }
    }
}

impl TryFrom<&str> for TaskReviewState {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "accepted" => Ok(Self::Accepted),
            "changes_requested" => Ok(Self::ChangesRequested),
            "declined" => Ok(Self::Declined),
            "unreviewed" => Ok(Self::Unreviewed),
            _ => Err(DbErr::Type("Invalid task review state".into())),
        }
    }
}

/// Whether a result's reviewer sent it back instead of accepting it.
pub(super) fn is_sent_back(review_state: &str) -> bool {
    matches!(
        TaskReviewState::try_from(review_state),
        Ok(TaskReviewState::ChangesRequested | TaskReviewState::Declined)
    )
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ReviewerRef {
    Id(String),
    IdOrUsername(String),
}

impl ReviewerRef {
    fn as_str(&self) -> &str {
        match self {
            Self::Id(value) | Self::IdOrUsername(value) => value,
        }
    }
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReviewTaskInput {
    #[builder(default = None)]
    pub reviewer: Option<ReviewerRef>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReviewTaskResult {
    pub task_id: Secret<String>,
    /// The namespace person the result is for.
    pub person_id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
    pub version: i64,
    pub review: TaskReviewState,
    pub review_words: String,
    pub review_reason: Option<String>,
    pub request: Option<crate::RequestRead<PersonRequest>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub say: Option<String>,
    /// Explains why the named reviewer was passed over, omitted on keyed replays.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reviewer_note: Option<String>,
    /// The review request's web address, given with `say`.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(skip)]
    pub task_random_id: Uuid,
    #[serde(skip)]
    pub request_id: Option<Uuid>,
}

pub(super) enum ReviewAskOutcome {
    NoReviewerYet,
    Opened {
        request: Box<space_person_request::Model>,
        say: Option<String>,
        address: Option<String>,
    },
}

impl ReviewAskOutcome {
    pub(super) fn into_words(self) -> (Option<String>, Option<String>) {
        match self {
            Self::NoReviewerYet => (None, None),
            Self::Opened { say, address, .. } => (say, address),
        }
    }
}

/// Asks for review on a Done task that has no open Result request.
pub async fn review_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: ReviewTaskInput,
) -> Result<ReviewTaskResult, TaskError> {
    if let Some(reviewer) = input.reviewer.as_ref() {
        validate_reviewer_ref(reviewer, true)?;
    }
    write
        .begin_operation(caller, WriteOperation::ReviewTask, target.into())
        .await??;
    prelock_review_space(write, caller, target).await?;
    let task = check_task(write.access(), caller, target.check(TaskAction::Review)).await?;
    ensure_no_open_result(write, caller, &task).await?;
    ensure_result_unreviewed(write.transaction(), &caller.tenant_id, &task).await?;
    let now = write.now_millis()?;
    let (outcome, reviewer_note) = ask_task_review(
        write,
        caller,
        (&task, input.reviewer.as_ref(), None),
        WriteOperation::ReviewTask,
        now,
    )
    .await?;
    if matches!(outcome, ReviewAskOutcome::Opened { .. }) {
        TaskResultRepository::builder()
            .connection(write.transaction())
            .build()
            .set_no_reviewer_yet(task.id, task.result_version, false, stored_time(now)?)
            .await?;
    }
    record_review_asked_event(write, caller, &task, &outcome);
    build_review_result(write, caller, &task, outcome, reviewer_note).await
}

/// Reconstructs the `review_task` outcome for idempotent replay.
pub async fn read_review_outcome(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    request_id: Option<Uuid>,
) -> Result<ReviewTaskResult, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id).await?;
                let settings = state.settings();
                if let Some(request_id) = request_id {
                    let request = person_request_result(
                        &caller.tenant_id,
                        Some(caller),
                        (handle, state),
                        Some(&task.space_id.to_string()),
                        ItemRef::Id(&request_id.to_string()),
                    )
                    .await
                    .map_err(anyhow::Error::from)?;
                    let words = super::request_reads::task_request_words(
                        (state, handle.transaction()),
                        caller,
                    )
                    .await?;
                    let request = match &words {
                        Some(words) => super::request_reads::waiting_read(&request.details, words),
                        None => request.into(),
                    };
                    let review_words = open_review_words(handle.transaction(), &task).await?;
                    return Ok(review_task_result(
                        settings,
                        &task,
                        (review_words, None),
                        None,
                        Some((request, request_id, None)),
                    ));
                }
                delivered_review_result(handle.transaction(), caller, &task, settings, None)
                    .await
                    .map(|(result, _)| result)
            },
        )
        .await
}

pub(super) fn validate_reviewer_ref(
    reviewer: &ReviewerRef,
    required: bool,
) -> Result<(), TaskError> {
    let raw = reviewer.as_str();
    if raw.trim().is_empty() || raw.contains('\0') {
        return Err(TaskError::Validation {
            field: "reviewer",
            code: if required && raw.is_empty() {
                "required"
            } else {
                "invalid"
            },
            detail: message!(messages, "core-validation-failed-reviewer"),
        });
    }
    if matches!(reviewer, ReviewerRef::Id(id) if stored_id(id).is_none()) {
        return Err(invalid_reviewer());
    }
    Ok(())
}

pub(super) async fn prelock_review_space(
    write: &Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<(), TaskError> {
    write
        .handle()
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let space_id = match target.path_space {
        Some(space) => tenant_space(write.transaction(), caller, space).await?.0.id,
        None => {
            resolve_task(write.transaction(), caller, None, target.task_id)
                .await?
                .ok_or(TaskAccessError::NotFound)?
                .space_id
        }
    };
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space_id.to_string())
        .await?;
    Ok(())
}

pub(super) async fn returned_by(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
) -> Result<Option<Uuid>, TaskError> {
    if task.result_version <= 1 {
        return Ok(None);
    }
    let previous = TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .by_task_version(task.id, task.result_version - 1)
        .await?;
    let Some(previous) =
        previous.filter(|row| row.review_state == TaskReviewState::ChangesRequested.as_str())
    else {
        return Ok(None);
    };
    Ok(TaskVerdictRepository::builder()
        .connection(transaction)
        .build()
        .latest_for_result(previous.id)
        .await?
        .map(|verdict| verdict.decided_by))
}

pub(super) async fn ask_task_review(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, reviewer, returner): (&space_task::Model, Option<&ReviewerRef>, Option<Uuid>),
    operation: WriteOperation,
    now: i64,
) -> Result<(ReviewAskOutcome, Option<String>), TaskError> {
    let (chosen, note) =
        resolve_review_target(write.transaction(), caller, task, (reviewer, returner)).await?;
    let reviewer_note = match note {
        Some(note) => {
            Some(review_routing_words(write.transaction(), &caller.tenant_id, note, chosen).await?)
        }
        None => None,
    };
    let Some(reviewer_id) = chosen else {
        TaskResultRepository::builder()
            .connection(write.transaction())
            .build()
            .set_no_reviewer_yet(task.id, task.result_version, true, stored_time(now)?)
            .await?;
        return Ok((ReviewAskOutcome::NoReviewerYet, reviewer_note));
    };
    let row = insert_result_request(write, caller, task, reviewer_id, now).await?;
    write.queue_arrival(
        row.tenant_id,
        super::request_arrivals::NewArrival::request(
            row.space_id,
            reviewer_id,
            row.id,
            row.from_task_id,
            row.created_at,
        ),
    );
    let refs = vec![object_refs("request", row.id, row.space_id)];
    let metadata = request_event_metadata(&row, REQUEST_CREATED, false);
    write.record_kind_metadata(
        operation,
        REQUEST_CREATED,
        &caller.tenant_id,
        (refs, metadata),
    );
    let shared = review_answers_shared_channel(write, caller).await?;
    let (say, address) = if shared {
        (None, None)
    } else {
        waiting_words(write, caller, &row, RequestWordClass::Look)
            .await
            .map_err(anyhow::Error::from)?
            .unzip()
    };
    Ok((
        ReviewAskOutcome::Opened {
            request: Box::new(row),
            say,
            address,
        },
        reviewer_note,
    ))
}

pub(super) struct TaskReviewContext<'a> {
    pub result_row: Option<&'a space_task_result::Model>,
    pub open_result: Option<space_person_request::Model>,
    pub latest_verdict: Option<&'a space_task_verdict::Model>,
    pub last_accepted_version: Option<i64>,
    pub used_by: Option<&'a str>,
    pub settings: &'a LibrarySettings,
    pub planner_person_id: Option<Uuid>,
}

pub(super) fn unreviewed_to_review_words(version: i64, last_accepted: Option<i64>) -> String {
    if version <= 1 {
        "to review".to_owned()
    } else if let Some(accepted) = last_accepted.filter(|accepted| *accepted < version) {
        format!("accepted v{accepted} · v{version} to review")
    } else {
        format!("v{version} to review")
    }
}

pub(super) fn append_used_by(words: String, used_by: Option<&str>) -> String {
    match used_by {
        Some(agent) => format!("{words} · used by {agent}"),
        None => words,
    }
}

pub(super) fn used_by_name(
    used_by_agent_id: Option<Uuid>,
    names: &HashMap<String, String>,
) -> Result<Option<&str>, DbErr> {
    used_by_agent_id
        .map(|id| {
            names
                .get(&id.to_string())
                .map(String::as_str)
                .ok_or_else(|| DbErr::Type("Missing used_by agent display name".into()))
        })
        .transpose()
}

pub(super) fn apply_task_review(
    task: &mut Task,
    context: TaskReviewContext<'_>,
    people: (&HashMap<String, String>, &HashSet<String>),
    grouped: bool,
) -> Result<(), DbErr> {
    if task.state != super::TaskState::Done {
        return Ok(());
    }
    let state = context
        .result_row
        .map(|row| TaskReviewState::try_from(row.review_state.as_str()))
        .transpose()?
        .unwrap_or(TaskReviewState::Unreviewed);
    task.review = Some(state);
    task.review_revision = Some(context.latest_verdict.map_or(0, |verdict| verdict.sequence));
    task.used_by = match (
        context.result_row.and_then(|row| row.used_by_agent_id),
        context.used_by,
    ) {
        (Some(id), Some(name)) => Some(AgentIdentity {
            id: id.to_string(),
            name: name.to_owned(),
        }),
        (Some(_), None) => return Err(DbErr::Type("Missing used_by agent display name".into())),
        (None, _) => None,
    };
    match state {
        TaskReviewState::Accepted | TaskReviewState::Declined => {
            task.review_words = Some(append_used_by(
                state.group_words().to_owned(),
                context.used_by,
            ));
            task.review_reason = None;
            task.review_request = None;
        }
        TaskReviewState::ChangesRequested => {
            if grouped {
                task.group = Some(super::TaskGroup::Returned);
            }
            task.review_words = Some(append_used_by(
                state.group_words().to_owned(),
                context.used_by,
            ));
            task.review_reason = context
                .latest_verdict
                .and_then(|verdict| verdict.reason.clone());
            task.review_request = None;
        }
        TaskReviewState::Unreviewed => {
            let open_result = context.open_result.clone();
            apply_unreviewed_review(task, open_result, &context, people, grouped)?;
        }
    }
    Ok(())
}

fn apply_unreviewed_review(
    task: &mut Task,
    open_result: Option<space_person_request::Model>,
    context: &TaskReviewContext<'_>,
    people: (&HashMap<String, String>, &HashSet<String>),
    grouped: bool,
) -> Result<(), DbErr> {
    let no_reviewer_yet = context.result_row.is_some_and(|row| row.no_reviewer_yet);
    let (last_accepted, used_by, settings) = (
        context.last_accepted_version,
        context.used_by,
        context.settings,
    );
    if let Some(request) = open_result {
        if grouped {
            task.group = Some(super::TaskGroup::ToReview);
        }
        task.review_words = Some(append_used_by(
            unreviewed_to_review_words(task.result_version, last_accepted),
            used_by,
        ));
        task.review_reason = None;
        task.review_request = Some(super::tasks::waiting_request_record(
            request, people, settings,
        )?);
    } else if no_reviewer_yet {
        let shown_person = former_person_name(&task.person, task.person_former);
        task.review_words = Some(delivered_review_words(&shown_person, used_by));
        task.review_reason = Some(no_reviewer_yet_reason());
        task.review_request = None;
    } else if let Some(planner) = task
        .planner_agent_name
        .as_deref()
        .or(task.planner.as_deref())
    {
        let shown_planner = if task.planner_agent_name.is_none()
            && let Some(id) = context.planner_person_id
        {
            former_person_name(planner, people.1.contains(&id.to_string()))
        } else {
            planner.to_owned()
        };
        task.review_words = Some(used_by.map_or_else(
            || format!("for {shown_planner}"),
            |agent| format!("used by {agent}"),
        ));
        task.review_reason = None;
        task.review_request = None;
    } else {
        let shown_person = former_person_name(&task.person, task.person_former);
        task.review_words = Some(delivered_review_words(&shown_person, used_by));
        task.review_reason = None;
        task.review_request = None;
    }
    Ok(())
}

pub(super) fn direct_delivery_say(key: &str, person: &str) -> String {
    format!(
        "{key} is delivered to {person}; no one outside {person}'s party will review it. Name a reviewer to ask for review."
    )
}

pub(super) fn delivered_review_words(person: &str, used_by: Option<&str>) -> String {
    append_used_by(format!("Delivered to {person}"), used_by)
}

pub(super) async fn no_reviewer_say(
    write: &Write<'_>,
    caller: &Caller,
    key: &str,
    person: &str,
) -> Result<Option<String>, TaskError> {
    if review_answers_shared_channel(write, caller).await? {
        return Ok(None);
    }
    let reason = no_reviewer_yet_reason();
    Ok(Some(format!("{key} is delivered to {person}. {reason}.")))
}

async fn review_answers_shared_channel(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<bool, TaskError> {
    answers_shared_channel(write, caller)
        .await
        .map_err(|error| match error {
            PersonRequestError::Caller(error) => TaskError::Caller(error),
            PersonRequestError::Database(error) => TaskError::Database(error),
            other => TaskError::Internal(other.into()),
        })
}

async fn ensure_no_open_result(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<(), TaskError> {
    let transaction = write.transaction();
    let Some(existing) = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .open_result_for_task(task.id)
        .await?
    else {
        return Ok(());
    };
    let task_key = Value::Text(format_key(KeyKind::Task, task.number));
    if super::request_reads::conceals_request_details(write.state(), transaction, caller)
        .await
        .map_err(|error| {
            error
                .downcast::<crate::CallerError>()
                .map_or_else(TaskError::Internal, TaskError::Caller)
        })?
    {
        return Err(concealed_review_open(write, caller, task_key, &existing).await?);
    }
    let request_key = Value::Text(format_key(
        KeyKind::Request,
        existing
            .number
            .ok_or_else(|| anyhow::anyhow!("Result request missing number"))?,
    ));
    let detail = match existing.waits_on {
        Some(id) => {
            let reviewer = people_names(transaction, &caller.tenant_id, &[id.to_string()])
                .await?
                .remove(&id.to_string())
                .ok_or_else(|| anyhow::anyhow!("Missing reviewer name"))?;
            message!(
                messages,
                "task-review-open",
                task = task_key,
                reviewer = Value::Text(reviewer),
                request = request_key
            )
        }
        None => message!(
            messages,
            "task-review-open-unassigned",
            task = task_key,
            request = request_key
        ),
    };
    Err(TaskError::ReviewOpen(detail))
}

async fn concealed_review_open(
    write: &Write<'_>,
    caller: &Caller,
    task_key: Value,
    existing: &space_person_request::Model,
) -> Result<TaskError, TaskError> {
    let addresses = super::request_reads::request_id_addresses(
        write.transaction(),
        &write.state().settings().web_base,
        &caller.tenant_id,
        &[(existing.id, existing.space_id)],
    )
    .await
    .map_err(anyhow::Error::from)?;
    Ok(TaskError::ReviewOpen(message!(
        messages,
        "task-review-open-unassigned",
        task = task_key,
        request = Value::Text(addresses[0].clone())
    )))
}

async fn ensure_result_unreviewed(
    transaction: &DatabaseTransaction,
    tenant: &str,
    task: &space_task::Model,
) -> Result<(), TaskError> {
    let result_row = TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .by_task_version(task.id, task.result_version)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Done task missing latest result"))?;
    if result_row.review_state == "unreviewed" {
        return Ok(());
    }
    let latest_verdict = TaskVerdictRepository::builder()
        .connection(transaction)
        .build()
        .latest_for_result(result_row.id)
        .await?;
    Err(already_decided_error(
        transaction,
        tenant,
        (task, &result_row),
        (None, latest_verdict.as_ref()),
    )
    .await?)
}

enum ReviewerNote {
    Returned(Uuid),
    Swapped(Uuid),
}

async fn resolve_review_target(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    (reviewer, returner): (Option<&ReviewerRef>, Option<Uuid>),
) -> Result<(Option<Uuid>, Option<ReviewerNote>), TaskError> {
    let members = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(&caller.tenant_id, &task.space_id.to_string())
        .await?;
    let named = if let Some(reviewer) = reviewer {
        Some(
            find_reviewer_member(transaction, &caller.tenant_id, &members, reviewer)
                .await?
                .filter(|member| member.role != "viewer")
                .ok_or_else(invalid_reviewer)?,
        )
    } else {
        None
    };
    if let Some(returner) = returner.filter(|id| {
        members
            .iter()
            .any(|member| member.account_id == *id && may_review(member, task.person_id))
    }) {
        let note = named
            .filter(|member| member.account_id != returner)
            .map(|member| ReviewerNote::Returned(member.account_id));
        return Ok((Some(returner), note));
    }
    if let Some(member) = named.filter(|member| may_review(member, task.person_id)) {
        return Ok((Some(member.account_id), None));
    }
    Ok((
        rotate_outside_lead(transaction, &caller.tenant_id, task).await?,
        named.map(|member| ReviewerNote::Swapped(member.account_id)),
    ))
}

fn may_review(member: &member::Model, person: Uuid) -> bool {
    member.role != "viewer"
        && (matches!(member.role.as_str(), "owner" | "admin") || member.account_id != person)
}

async fn review_routing_words(
    transaction: &DatabaseTransaction,
    tenant: &str,
    note: ReviewerNote,
    chosen: Option<Uuid>,
) -> Result<String, TaskError> {
    let named = match note {
        ReviewerNote::Returned(named) | ReviewerNote::Swapped(named) => named,
    };
    let ids = [Some(named), chosen]
        .into_iter()
        .flatten()
        .map(|id| id.to_string())
        .collect::<Vec<_>>();
    let names = people_names(transaction, tenant, &ids).await?;
    let name = |id: Uuid| {
        names
            .get(&id.to_string())
            .cloned()
            .map(Value::Text)
            .ok_or_else(|| anyhow::anyhow!("Missing reviewer name"))
    };
    let named = name(named)?;
    let words = match (note, chosen) {
        (ReviewerNote::Returned(_), Some(chosen)) => message!(
            messages,
            "task-reviewer-returned",
            named = named,
            reviewer = name(chosen)?
        ),
        (ReviewerNote::Swapped(_), Some(chosen)) => message!(
            messages,
            "task-reviewer-swapped",
            named = named,
            reviewer = name(chosen)?
        ),
        (_, None) => message!(messages, "task-reviewer-swapped-none", named = named),
    };
    Ok(words.english())
}

async fn find_reviewer_member<'a>(
    transaction: &DatabaseTransaction,
    tenant: &str,
    members: &'a [member::Model],
    reviewer: &ReviewerRef,
) -> Result<Option<&'a member::Model>, TaskError> {
    let account_id = match reviewer {
        ReviewerRef::Id(id) => stored_id(id),
        ReviewerRef::IdOrUsername(value) => match stored_id(value) {
            Some(id) => Some(id),
            None => person_by_username(transaction, tenant, value)
                .await
                .map_err(SpaceAccessError::from)?
                .and_then(|person| stored_id(&person.id)),
        },
    };
    Ok(account_id.and_then(|id| members.iter().find(|member| member.account_id == id)))
}

async fn rotate_outside_lead(
    transaction: &DatabaseTransaction,
    tenant: &str,
    task: &space_task::Model,
) -> Result<Option<Uuid>, TaskError> {
    let leads = next_leads_excluding(transaction, tenant, task.space_id, 1, Some(task.person_id))
        .await
        .map_err(anyhow::Error::from)?;
    Ok(leads.into_iter().next().flatten())
}

async fn insert_result_request(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    reviewer_id: Uuid,
    now: i64,
) -> Result<space_person_request::Model, TaskError> {
    let identifiers = next_identifiers(write, &task.space_id.to_string()).await?;
    let row = new_result_request(caller, task, reviewer_id, now, identifiers)?;
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![row.clone().into_active_model()])
        .await?;
    Ok(row)
}

fn new_result_request(
    caller: &Caller,
    task: &space_task::Model,
    reviewer_id: Uuid,
    now: i64,
    (number, link_token): (i64, String),
) -> Result<space_person_request::Model, TaskError> {
    Ok(space_person_request::Model {
        text_folded: String::new(),
        id: primary_key(),
        tenant_id: require_stored_id(&caller.tenant_id)?,
        space_id: Some(task.space_id),
        number: Some(number),
        link_token,
        requested_by: task.person_id,
        requester_agent_id: caller.agent_id(),
        reverses_decision: None,
        from_task_id: Some(task.id),
        open_task_id: None,
        goal_id: None,
        gate: None,
        opened_by: None,
        opened_at: None,
        opening_id: None,
        waits_on: Some(reviewer_id),
        status: "pending".into(),
        kind: "result".into(),
        cause: None,
        reason: None,
        reason_code: None,
        reason_values: None,
        decided_by: None,
        decided_at: None,
        created_at: stored_time(now)?,
        target_version: task.result_version,
        blocking: false,
        words_removed: false,
        words_removed_notice_pending: false,
        prompt: task.result_headline.clone(),
        why: None,
        meanwhile: None,
        if_no_answer_text: None,
        if_no_answer_at: None,
        options: None,
        values: None,
        details: None,
        decided_channel: None,
        decided_device: None,
        decided_tool: None,
        decision_id: None,
        resolution_decision: None,
        resolution_option_id: None,
        take_option_id: None,
        take_ended_at: None,
        resolution_text: None,
        from_task_deleted: false,
        picked_up_at: None,
        reminded_at: None,
        acknowledged_for: None,
        acknowledged_decision_id: None,
        host_kind: None,
        host_target: None,
        host_target_kind: None,
        host_words: None,
        operation: None,
        arguments: None,
        opened_for_join: false,
    })
}

fn record_review_asked_event(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    outcome: &ReviewAskOutcome,
) {
    let mut reference = object_refs("task", task.id, Some(task.space_id));
    reference.version = (task.result_version > 0).then_some(task.result_version);
    if let Some(record) = reference.record.as_mut() {
        record.key = Some(format_key(KeyKind::Task, task.number));
    }
    let metadata = match outcome {
        ReviewAskOutcome::NoReviewerYet => {
            BTreeMap::from([("no_reviewer_yet".into(), json!(true))])
        }
        ReviewAskOutcome::Opened { request, .. } => {
            let request_key = request
                .number
                .map(|number| format_key(KeyKind::Request, number));
            BTreeMap::from([
                ("no_reviewer_yet".into(), json!(false)),
                ("request_id".into(), json!(request.id)),
                ("request_key".into(), json!(request_key)),
                ("reviewer_id".into(), json!(request.waits_on)),
            ])
        }
    };
    write.record_kind_metadata(
        WriteOperation::ReviewTask,
        TASK_REVIEW_ASKED,
        &caller.tenant_id,
        (vec![reference], metadata),
    );
}

async fn build_review_result(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    outcome: ReviewAskOutcome,
    reviewer_note: Option<String>,
) -> Result<ReviewTaskResult, TaskError> {
    let settings = write.state().settings();
    match outcome {
        ReviewAskOutcome::Opened {
            request,
            say,
            address,
        } => {
            let projected = person_request_result(
                &caller.tenant_id,
                Some(caller),
                (write.handle(), write.state()),
                Some(&task.space_id.to_string()),
                ItemRef::Id(&request.id.to_string()),
            )
            .await
            .map_err(anyhow::Error::from)?;
            let review_words = open_review_words(write.transaction(), task).await?;
            let mut result = review_task_result(
                settings,
                task,
                (review_words, None),
                reviewer_note,
                Some((projected.into(), request.id, address)),
            );
            result.say = say;
            Ok(result)
        }
        ReviewAskOutcome::NoReviewerYet => {
            let (mut result, person) =
                delivered_review_result(write.transaction(), caller, task, settings, reviewer_note)
                    .await?;
            result.say = no_reviewer_say(write, caller, &result.key, &person).await?;
            Ok(result)
        }
    }
}

fn review_task_result(
    settings: &crate::LibrarySettings,
    task: &space_task::Model,
    (review_words, review_reason): (String, Option<String>),
    reviewer_note: Option<String>,
    request: Option<(crate::RequestRead<PersonRequest>, Uuid, Option<String>)>,
) -> ReviewTaskResult {
    let (request, request_id, address) = match request {
        Some((request, id, address)) => (Some(request), Some(id), address),
        None => (None, None, None),
    };
    ReviewTaskResult::builder()
        .task_id(Secret::from(encode_task_id(task.random_id)))
        .person_id(task.person_id.to_string())
        .key(format_key(KeyKind::Task, task.number))
        .short_link(super::short_links::short_link(
            settings,
            super::short_links::LinkKind::Task,
            &task.link_token,
        ))
        .title(task.title.clone())
        .version(task.result_version)
        .review(TaskReviewState::Unreviewed)
        .review_words(review_words)
        .review_reason(review_reason)
        .request(request)
        .reviewer_note(reviewer_note)
        .address(address)
        .task_random_id(task.random_id)
        .request_id(request_id)
        .build()
}

async fn delivered_review_result(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    settings: &LibrarySettings,
    reviewer_note: Option<String>,
) -> Result<(ReviewTaskResult, String), TaskError> {
    let person_id = task.person_id.to_string();
    let person = people_names(transaction, &caller.tenant_id, from_ref(&person_id))
        .await?
        .remove(&person_id)
        .ok_or_else(|| anyhow::anyhow!("Missing task person name"))?;
    let result_row = TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .by_task_version(task.id, task.result_version)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Done task missing latest result"))?;
    let used_by = if let Some(id) = result_row.used_by_agent_id {
        let agents = agent_names_for_caller(transaction, &[task.space_id], caller).await?;
        Some(agent_name(&agents, id)?)
    } else {
        None
    };
    let result = review_task_result(
        settings,
        task,
        (
            delivered_review_words(&person, used_by.as_deref()),
            Some(no_reviewer_yet_reason()),
        ),
        reviewer_note,
        None,
    );
    Ok((result, person))
}

async fn open_review_words(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
) -> Result<String, TaskError> {
    let last_accepted = if task.result_version > 1 {
        TaskResultRepository::builder()
            .connection(transaction)
            .build()
            .last_accepted_versions(&[task.id])
            .await?
            .remove(&task.id)
    } else {
        None
    };
    Ok(unreviewed_to_review_words(
        task.result_version,
        last_accepted,
    ))
}

fn no_reviewer_yet_reason() -> String {
    message!(messages, "task-review-unassigned").english()
}

fn invalid_reviewer() -> TaskError {
    TaskError::Validation {
        field: "reviewer",
        code: "invalid",
        detail: message!(messages, "core-validation-failed-reviewer"),
    }
}
