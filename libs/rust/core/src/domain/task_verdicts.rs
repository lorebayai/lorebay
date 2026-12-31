use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use lorebay_messages::{Message, Value, message};
use lorebay_types::Secret;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ActiveModelTrait, ActiveValue::Set, DatabaseTransaction, DbErr, IntoActiveModel};
use serde::Serialize;
use serde_json::{Map, Value as JsonValue, json};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{
    agent_name, agent_names, agent_names_for_reader, former_person_name, qualifies_for_caller,
};
use super::decision_channel::DecisionChannel;
use super::export_build::load_export_people;
use super::id::{encode_task_id, primary_key};
use super::key::{KeyKind, format_key};
use super::people::{names_and_former, people_names};
use super::person_request_list::build_request_relay;
use super::request_arrivals::NewArrival;
use super::request_decide::{decided_channel_and_device, event_parts};
use super::request_relays::{
    RelayAct, RelayContext, RelayTarget, refusal_words, relay_gate, relay_words,
};
use super::space_access::{SpaceAccessError, SpaceRole, role_in_space, tenant_space};
use super::spaces::space_identity;
use super::stored::{require_stored_id, stored_time, wire_time};
use super::task_access::{TaskAccessError, TaskAction, check_task, resolve_task};
use super::task_endings::{clean_task_text, resolve_duplicate_task};
use super::task_review::TaskReviewState;
use super::tasks::{ParentTask, TaskError, TaskTarget, readable_task, readable_tasks};
use super::{
    DecisionTarget, NotMe, NotMeRead, PersonRequestError, PersonRequestPerson, RequestRelay,
    read_not_me_states,
};
use crate::entity::{
    space_person_request, space_request_relay, space_task, space_task_result, space_task_verdict,
};
use crate::events::REQUEST_RESOLVED;
use crate::operation::object_refs;
use crate::repository::{
    MemberRepository, PersonRequestRepository, RequestRelayRepository, TaskRepository,
    TaskResultRepository, TaskVerdictRepository,
};
use crate::{
    Caller, EventKind, LibraryState, TargetKind, TextSanitizer, Write, WriteOperation,
    lock_tenant_for_write, messages, read_role,
};

pub const TASK_ACCEPTED: EventKind = EventKind {
    name: "task.accepted",
    version: 1,
};

pub const TASK_DECLINED: EventKind = EventKind {
    name: "task.declined",
    version: 1,
};

pub const TASK_RETURNED: EventKind = EventKind {
    name: "task.returned",
    version: 1,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskReturnTag {
    HasErrors,
    Incomplete,
    NeedsEvidence,
}

impl TaskReturnTag {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::HasErrors => "has_errors",
            Self::Incomplete => "incomplete",
            Self::NeedsEvidence => "needs_evidence",
        }
    }
}

impl TryFrom<&str> for TaskReturnTag {
    type Error = TaskError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "has_errors" => Ok(Self::HasErrors),
            "incomplete" => Ok(Self::Incomplete),
            "needs_evidence" => Ok(Self::NeedsEvidence),
            _ => Err(TaskError::Validation {
                field: "tag",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-return-tag"),
            }),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskDeclineReason {
    Duplicate,
    NotNeeded,
    WrongApproach,
}

impl TaskDeclineReason {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Duplicate => "duplicate",
            Self::NotNeeded => "not_needed",
            Self::WrongApproach => "wrong_approach",
        }
    }
}

impl TryFrom<&str> for TaskDeclineReason {
    type Error = TaskError;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "duplicate" => Ok(Self::Duplicate),
            "not_needed" => Ok(Self::NotNeeded),
            "wrong_approach" => Ok(Self::WrongApproach),
            _ => Err(TaskError::Validation {
                field: "reason",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-decline-reason"),
            }),
        }
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AcceptTaskInput {
    pub version: i64,
    #[builder(default = 0)]
    pub review_revision: i64,
    #[builder(default = None)]
    pub quote: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ReturnTaskInput {
    pub version: i64,
    pub reason: super::TaskReason,
    #[builder(default = None)]
    pub tag: Option<TaskReturnTag>,
    #[builder(default = 0)]
    pub review_revision: i64,
    #[builder(default = None)]
    pub quote: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DeclineTaskInput {
    pub version: i64,
    pub reason: TaskDeclineReason,
    #[builder(default = None)]
    pub of: Option<String>,
    #[builder(default = 0)]
    pub review_revision: i64,
    #[builder(default = None)]
    pub quote: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskVerdictPerson {
    pub id: String,
    pub name: String,
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskVerdict {
    pub id: String,
    pub sequence: i64,
    pub version: i64,
    pub verdict: TaskReviewState,
    pub by: TaskVerdictPerson,
    pub at: i64,
    pub channel: String,
    pub channel_code: Option<String>,
    pub channel_values: Map<String, JsonValue>,
    pub own_party: bool,
    pub words: String,
    pub reason: Option<String>,
    pub tag: Option<TaskReturnTag>,
    pub decline_reason: Option<TaskDeclineReason>,
    pub decline_of: Option<ParentTask>,
    pub relay: Option<RequestRelay>,
    pub voided_by: Option<TaskVerdictPerson>,
    #[builder(default = None)]
    pub not_me: Option<NotMe>,
}

impl TaskVerdict {
    pub(super) fn decline_detail(&self) -> Option<String> {
        if self.verdict != TaskReviewState::Declined {
            return None;
        }
        let mut detail =
            decline_category(self.decline_reason, self.decline_of.as_ref()).unwrap_or_default();
        append_take_back(&mut detail, self.voided_by.as_ref());
        Some(detail)
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskVerdictOutcome {
    pub outcome: String,
    pub task_id: Secret<String>,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
    pub version: i64,
    pub review: TaskReviewState,
    pub review_words: String,
    pub review_revision: i64,
    pub verdict: TaskVerdict,
}

enum VerdictRequest {
    Accept(AcceptTaskInput),
    Decline(DeclineTaskInput),
    Return(ReturnTaskInput),
}

impl VerdictRequest {
    const fn operation(&self) -> WriteOperation {
        match self {
            Self::Accept(_) => WriteOperation::AcceptTask,
            Self::Decline(_) => WriteOperation::DeclineTask,
            Self::Return(_) => WriteOperation::ReturnTask,
        }
    }

    const fn action(&self) -> TaskAction {
        match self {
            Self::Accept(_) => TaskAction::Accept,
            Self::Decline(_) => TaskAction::Decline,
            Self::Return(_) => TaskAction::Return,
        }
    }

    const fn event_kind(&self) -> EventKind {
        match self {
            Self::Accept(_) => TASK_ACCEPTED,
            Self::Decline(_) => TASK_DECLINED,
            Self::Return(_) => TASK_RETURNED,
        }
    }

    const fn resolution_decision(&self) -> &'static str {
        match self {
            Self::Accept(_) => "accept_task",
            Self::Decline(_) => "decline_task",
            Self::Return(_) => "return_task",
        }
    }

    const fn version(&self) -> i64 {
        match self {
            Self::Accept(input) => input.version,
            Self::Decline(input) => input.version,
            Self::Return(input) => input.version,
        }
    }

    const fn review_revision(&self) -> i64 {
        match self {
            Self::Accept(input) => input.review_revision,
            Self::Decline(input) => input.review_revision,
            Self::Return(input) => input.review_revision,
        }
    }

    const fn relay_act(&self) -> RelayAct {
        match self {
            Self::Accept(_) => RelayAct::AcceptTask,
            Self::Decline(_) => RelayAct::DeclineTask,
            Self::Return(_) => RelayAct::ReturnTask,
        }
    }

    fn quote(&self) -> Option<&str> {
        match self {
            Self::Accept(input) => input.quote.as_deref(),
            Self::Decline(input) => input.quote.as_deref(),
            Self::Return(input) => input.quote.as_deref(),
        }
    }
}

struct PreparedVerdict {
    verdict: TaskReviewState,
    own_party: bool,
    reason: Option<String>,
    return_tag: Option<TaskReturnTag>,
    decline_reason: Option<TaskDeclineReason>,
    decline_of_task_id: Option<Uuid>,
}

/// Records an acceptance verdict on a Done task's latest result version.
pub async fn accept_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: AcceptTaskInput,
) -> Result<TaskVerdictOutcome, TaskError> {
    decide_task_verdict(write, caller, target, VerdictRequest::Accept(input)).await
}

/// Records a return verdict on a Done task's latest result version.
pub async fn return_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: ReturnTaskInput,
) -> Result<TaskVerdictOutcome, TaskError> {
    decide_task_verdict(write, caller, target, VerdictRequest::Return(input)).await
}

/// Records a decline verdict on a Done task's latest result version.
pub async fn decline_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: DeclineTaskInput,
) -> Result<TaskVerdictOutcome, TaskError> {
    decide_task_verdict(write, caller, target, VerdictRequest::Decline(input)).await
}

/// Reconstructs a verdict outcome for idempotent HTTP replay.
pub async fn read_task_verdict(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    verdict_id: Uuid,
) -> Result<TaskVerdictOutcome, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            crate::CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id).await?;
                let verdicts = TaskVerdictRepository::builder()
                    .connection(handle.transaction())
                    .build();
                let verdict_row = verdicts
                    .by_id(verdict_id)
                    .await?
                    .ok_or(TaskError::NotFound)?;
                let result_row = TaskResultRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(verdict_row.task_result_id)
                    .await?
                    .filter(|row| row.task_id == task.id)
                    .ok_or(TaskError::NotFound)?;
                let current_revision = verdicts
                    .latest_for_result(result_row.id)
                    .await?
                    .map_or(0, |row| row.sequence);
                build_verdict_outcome(
                    handle.transaction(),
                    (state, caller),
                    (&task, &result_row),
                    (verdict_row, current_revision),
                )
                .await
            },
        )
        .await
}

async fn decide_task_verdict(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    request: VerdictRequest,
) -> Result<TaskVerdictOutcome, TaskError> {
    validate_verdict_request(caller, &request)?;
    write
        .begin_operation(caller, request.operation(), target.into())
        .await??;
    let (_, space_id) = reachability_precheck(write, caller, target).await?;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_space(&space_id.to_string())
        .await?;
    let task = check_task(write.access(), caller, target.check(request.action())).await?;
    apply_verdict(write, caller, target, &task, request).await
}

fn validate_verdict_request(caller: &Caller, request: &VerdictRequest) -> Result<(), TaskError> {
    if caller.is_agent() {
        caller.agent()?;
    }
    if request.version() < 1 {
        return Err(TaskError::Validation {
            field: "version",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-positive-version"),
        });
    }
    if request.review_revision() < 0 {
        return Err(TaskError::Validation {
            field: "review_revision",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-non-negative-revision"),
        });
    }
    if let VerdictRequest::Decline(input) = request {
        if input.reason == TaskDeclineReason::Duplicate
            && input.of.as_deref().is_none_or(|of| of.trim().is_empty())
        {
            return Err(TaskError::Validation {
                field: "of",
                code: "required",
                detail: message!(messages, "core-validation-failed-other-task"),
            });
        }
        if input.reason != TaskDeclineReason::Duplicate && input.of.is_some() {
            return Err(TaskError::Validation {
                field: "of",
                code: "invalid",
                detail: message!(messages, "core-validation-failed-decline-duplicate-only"),
            });
        }
    }
    Ok(())
}

pub(super) async fn reachability_precheck(
    write: &Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<(Uuid, Uuid), TaskAccessError> {
    write
        .handle()
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let path = match target.path_space {
        Some(space) => Some(tenant_space(write.transaction(), caller, space).await?.0),
        None => None,
    };
    let task = resolve_task(write.transaction(), caller, path.as_ref(), target.task_id)
        .await?
        .filter(|task| path.as_ref().is_none_or(|space| task.space_id == space.id))
        .ok_or(TaskAccessError::NotFound)?;
    role_in_space(write.handle(), caller, &task.space_id.to_string())
        .await
        .map_err(TaskAccessError::from)?
        .ok_or(TaskAccessError::NotFound)?;
    Ok((task.id, task.space_id))
}

struct StandingVerdicts {
    latest: Option<space_task_verdict::Model>,
    previous_revision: i64,
    highest_sequence: i64,
}

async fn apply_verdict(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    task: &space_task::Model,
    request: VerdictRequest,
) -> Result<TaskVerdictOutcome, TaskError> {
    let result_row = TaskResultRepository::builder()
        .connection(write.transaction())
        .build()
        .by_task_version(task.id, task.result_version)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Done task missing latest result"))?;
    let (open_request, standing) =
        lock_request_and_verdicts(write.transaction(), task, result_row.id).await?;
    let caller_person_id = require_stored_id(caller.person_id())?;
    let same_party = result_row.person_id == caller_person_id;
    let relay = prepare_relay_verdict(
        write,
        caller,
        (task, &result_row, open_request.as_ref()),
        &request,
        same_party,
    )
    .await?;
    let payload = prepare_verdict_payload(
        (write, caller),
        task,
        target.path_space,
        &request,
        same_party,
    )
    .await?;
    finish_verdict_write(
        write,
        caller,
        (task, &result_row, open_request, standing),
        (&request, &payload, relay.as_ref()),
    )
    .await
}

async fn finish_verdict_write(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, result_row, open_request, standing): (
        &space_task::Model,
        &space_task_result::Model,
        Option<space_person_request::Model>,
        StandingVerdicts,
    ),
    (request, payload, relay): (&VerdictRequest, &PreparedVerdict, Option<&RelayContext>),
) -> Result<TaskVerdictOutcome, TaskError> {
    let caller_person_id = require_stored_id(caller.person_id())?;
    let current_revision = standing.latest.as_ref().map_or(0, |row| row.sequence);
    if let Some(first) = standing.latest.as_ref().filter(|row| {
        is_same_person_repeat(
            row,
            caller_person_id,
            payload,
            request.review_revision(),
            (current_revision, standing.previous_revision),
        )
    }) {
        write.finish_without_record();
        return build_verdict_outcome(
            write.transaction(),
            (write.state(), caller),
            (task, result_row),
            (first.clone(), current_revision),
        )
        .await;
    }
    ensure_transition_allowed(
        write.transaction(),
        &caller.tenant_id,
        (
            task,
            result_row,
            open_request.as_ref(),
            standing.latest.as_ref(),
        ),
        (request.review_revision(), current_revision, payload.verdict),
    )
    .await?;
    persist_verdict(
        write,
        caller,
        (task, result_row, open_request, standing.latest.as_ref()),
        (request, payload, relay, standing.highest_sequence + 1),
    )
    .await
}

async fn prepare_relay_verdict(
    write: &Write<'_>,
    caller: &Caller,
    (task, result_row, open_request): (
        &space_task::Model,
        &space_task_result::Model,
        Option<&space_person_request::Model>,
    ),
    request: &VerdictRequest,
    same_party: bool,
) -> Result<Option<RelayContext>, TaskError> {
    let relay_target = RelayTarget::Result {
        task,
        version: request.version(),
        request: open_request,
    };
    let sign_in = relay_gate(
        write,
        caller,
        relay_target,
        (request.quote().is_some(), request.relay_act()),
    )
    .await
    .map_err(task_relay_error)?;
    check_latest_version(write, caller, (task, open_request), request).await?;
    check_accept_party(write, caller, (task, open_request), request, same_party).await?;
    check_making_agent_accept(write, caller, (task, result_row, open_request), request).await?;
    relay_words(
        write,
        caller,
        RelayTarget::Result {
            task,
            version: result_row.version,
            request: open_request,
        },
        (
            sign_in,
            request.quote().map(str::to_owned),
            request.relay_act(),
        ),
    )
    .await
    .map_err(task_relay_error)
}

pub(super) async fn standing_verdicts_for_result(
    transaction: &DatabaseTransaction,
    tenant: Uuid,
    result_id: Uuid,
) -> Result<(Vec<space_task_verdict::Model>, i64), DbErr> {
    let all = TaskVerdictRepository::builder()
        .connection(transaction)
        .build()
        .for_results(&[result_id])
        .await?;
    let highest_sequence = all.last().map_or(0, |row| row.sequence);
    let ids: Vec<Uuid> = all.iter().map(|row| row.id).collect();
    let voided: HashSet<Uuid> = RequestRelayRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(tenant, &ids)
        .await?
        .into_iter()
        .filter(|relay| relay.voided_at.is_some())
        .map(|relay| relay.id)
        .collect();
    let standing = all
        .into_iter()
        .filter(|row| !voided.contains(&row.id))
        .collect();
    Ok((standing, highest_sequence))
}

async fn lock_request_and_verdicts(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    result_id: Uuid,
) -> Result<(Option<space_person_request::Model>, StandingVerdicts), TaskError> {
    let open_request = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .lock_open_result_for_task(task.id)
        .await?;
    let (mut standing, highest_sequence) =
        standing_verdicts_for_result(transaction, task.tenant_id, result_id).await?;
    let latest = standing.pop();
    let previous_revision = standing.last().map_or(0, |row| row.sequence);
    Ok((
        open_request,
        StandingVerdicts {
            latest,
            previous_revision,
            highest_sequence,
        },
    ))
}

async fn check_latest_version(
    write: &Write<'_>,
    caller: &Caller,
    (task, open_request): (&space_task::Model, Option<&space_person_request::Model>),
    request: &VerdictRequest,
) -> Result<(), TaskError> {
    let given_version = request.version();
    if given_version == task.result_version {
        return Ok(());
    }
    let key = Value::Text(format_key(KeyKind::Task, task.number));
    let latest = Value::Count(task.result_version);
    let given = Value::Count(given_version);
    if !caller.is_agent() {
        return Err(TaskError::VersionChanged(message!(
            messages,
            "task-result-changed",
            task = key,
            latest = latest,
            given = given
        )));
    }
    let target = RelayTarget::Result {
        task,
        version: task.result_version,
        request: open_request,
    };
    let words = refusal_words(write, caller, target, request.relay_act())
        .await
        .map_err(task_relay_error)?;
    let person = Value::Text(words.person);
    let detail = match words.link {
        Some(link) => message!(
            messages,
            "request-version-changed-agent-at",
            task = key,
            latest = latest,
            given = given,
            person = person,
            link = Value::Text(link)
        ),
        None => message!(
            messages,
            "request-version-changed-agent",
            task = key,
            latest = latest,
            given = given,
            person = person
        ),
    };
    Err(TaskError::VersionChanged(detail))
}

async fn check_accept_party(
    write: &Write<'_>,
    caller: &Caller,
    (task, open_request): (&space_task::Model, Option<&space_person_request::Model>),
    request: &VerdictRequest,
    same_party: bool,
) -> Result<(), TaskError> {
    if !matches!(request, VerdictRequest::Accept(_)) || !same_party {
        return Ok(());
    }
    let role = read_role(
        write.transaction(),
        caller.person_id(),
        &task.space_id.to_string(),
    )
    .await
    .map_err(TaskAccessError::from)?
    .ok_or(TaskAccessError::NotFound)?;
    if role != SpaceRole::Contributor {
        return Ok(());
    }
    let key = format_key(KeyKind::Task, task.number);
    let mut names = people_names(
        write.transaction(),
        &caller.tenant_id,
        &[caller.person_id().to_owned()],
    )
    .await?;
    let person = names
        .remove(caller.person_id())
        .ok_or_else(|| anyhow::anyhow!("Missing caller person name"))?;
    let space = space_identity(write.handle(), &task.space_id.to_string()).await?;
    let link = if caller.is_agent() {
        let target = RelayTarget::Result {
            task,
            version: task.result_version,
            request: open_request,
        };
        let words = refusal_words(write, caller, target, RelayAct::AcceptTask)
            .await
            .map_err(task_relay_error)?;
        words.link
    } else {
        None
    };
    Err(TaskError::OwnPartyAccept(own_party_accept_message(
        key, person, space.name, link,
    )))
}

fn own_party_accept_message(
    key: String,
    person: String,
    space: String,
    link: Option<String>,
) -> Message {
    let (task, person, space) = (Value::Text(key), Value::Text(person), Value::Text(space));
    match link {
        Some(link) => message!(
            messages,
            "core-access-role-not-allowed-own-party-accept-at",
            task = task,
            person = person,
            space = space,
            link = Value::Text(link)
        ),
        None => message!(
            messages,
            "core-access-role-not-allowed-own-party-accept",
            task = task,
            person = person,
            space = space
        ),
    }
}

async fn check_making_agent_accept(
    write: &Write<'_>,
    caller: &Caller,
    (task, result_row, open_request): (
        &space_task::Model,
        &space_task_result::Model,
        Option<&space_person_request::Model>,
    ),
    request: &VerdictRequest,
) -> Result<(), TaskError> {
    if !caller.is_agent()
        || !matches!(request, VerdictRequest::Accept(_))
        || caller.agent_id() != Some(result_row.agent_id)
    {
        return Ok(());
    }
    let target = RelayTarget::Result {
        task,
        version: result_row.version,
        request: open_request,
    };
    let words = refusal_words(write, caller, target, RelayAct::AcceptTask)
        .await
        .map_err(task_relay_error)?;
    let task_key = Value::Text(format_key(KeyKind::Task, task.number));
    let version = Value::Count(result_row.version);
    let agent = Value::Text(words.agent);
    let person = Value::Text(words.person);
    let detail = match words.link {
        Some(link) => message!(
            messages,
            "request-relay-not-allowed-accept-at",
            task = task_key,
            version = version,
            agent = agent,
            person = person,
            link = Value::Text(link)
        ),
        None => message!(
            messages,
            "request-relay-not-allowed-accept",
            task = task_key,
            version = version,
            agent = agent,
            person = person
        ),
    };
    Err(TaskError::RelayNotAllowed(detail))
}

pub(super) fn task_relay_error(error: PersonRequestError) -> TaskError {
    match error {
        PersonRequestError::Caller(error) => TaskError::Caller(error),
        PersonRequestError::Database(error) => TaskError::Database(error),
        PersonRequestError::NotFound => TaskError::NotFound,
        PersonRequestError::NeedsClick(wait) => TaskError::NeedsClick(wait),
        PersonRequestError::RelayNotAllowed(detail) => TaskError::RelayNotAllowed(detail),
        PersonRequestError::TooManyCharacters { field, .. } => TaskError::Validation {
            field,
            code: "too_long",
            detail: error.message(),
        },
        PersonRequestError::Validation { field, detail } => TaskError::Validation {
            field,
            code: "invalid",
            detail,
        },
        other => TaskError::Internal(anyhow::anyhow!(other)),
    }
}

async fn prepare_verdict_payload(
    (write, caller): (&Write<'_>, &Caller),
    task: &space_task::Model,
    path_space: Option<&str>,
    request: &VerdictRequest,
    same_party: bool,
) -> Result<PreparedVerdict, TaskError> {
    let key = format_key(KeyKind::Task, task.number);
    match request {
        VerdictRequest::Accept(_) => Ok(PreparedVerdict {
            verdict: TaskReviewState::Accepted,
            own_party: same_party,
            reason: None,
            return_tag: None,
            decline_reason: None,
            decline_of_task_id: None,
        }),
        VerdictRequest::Return(input) => {
            let mut sanitizer = TextSanitizer::new();
            let reason: super::TaskReason = clean_task_text(
                input.reason.clone().into(),
                &format!("{key}'s return reason"),
                "reason",
                &mut sanitizer,
                write.state().settings().core.texts.reason,
            )?;
            Ok(PreparedVerdict {
                verdict: TaskReviewState::ChangesRequested,
                own_party: false,
                reason: Some(reason.into()),
                return_tag: input.tag,
                decline_reason: None,
                decline_of_task_id: None,
            })
        }
        VerdictRequest::Decline(input) => {
            let decline_of_task_id = match (input.reason, input.of.as_deref()) {
                (TaskDeclineReason::Duplicate, Some(reference)) => Some(
                    resolve_duplicate_task((write, caller), task, path_space, reference, "of")
                        .await?
                        .id,
                ),
                _ => None,
            };
            Ok(PreparedVerdict {
                verdict: TaskReviewState::Declined,
                own_party: false,
                reason: None,
                return_tag: None,
                decline_reason: Some(input.reason),
                decline_of_task_id,
            })
        }
    }
}

fn is_same_person_repeat(
    standing: &space_task_verdict::Model,
    caller_person_id: Uuid,
    payload: &PreparedVerdict,
    expected_revision: i64,
    (current_revision, previous_revision): (i64, i64),
) -> bool {
    standing.decided_by == caller_person_id
        && (expected_revision == current_revision || expected_revision == previous_revision)
        && standing.verdict == payload.verdict.as_str()
        && standing.reason == payload.reason
        && standing.return_tag.as_deref() == payload.return_tag.map(TaskReturnTag::as_str)
        && standing.decline_reason.as_deref()
            == payload.decline_reason.map(TaskDeclineReason::as_str)
        && standing.decline_of_task_id == payload.decline_of_task_id
}

async fn ensure_transition_allowed(
    transaction: &DatabaseTransaction,
    tenant: &str,
    (task, result_row, open_request, latest_verdict): (
        &space_task::Model,
        &space_task_result::Model,
        Option<&space_person_request::Model>,
        Option<&space_task_verdict::Model>,
    ),
    (expected_revision, current_revision, next_verdict): (i64, i64, TaskReviewState),
) -> Result<(), TaskError> {
    let allowed = expected_revision == current_revision
        && matches!(
            (result_row.review_state.as_str(), next_verdict),
            ("unreviewed", _)
                | (
                    "accepted",
                    TaskReviewState::ChangesRequested | TaskReviewState::Declined
                )
                | (
                    "changes_requested",
                    TaskReviewState::Accepted | TaskReviewState::Declined
                )
        );
    if allowed {
        return Ok(());
    }
    Err(already_decided_error(
        transaction,
        tenant,
        (task, result_row),
        (open_request, latest_verdict),
    )
    .await?)
}

pub(super) async fn already_decided_error(
    transaction: &DatabaseTransaction,
    tenant: &str,
    (task, result_row): (&space_task::Model, &space_task_result::Model),
    (open_request, latest_verdict): (
        Option<&space_person_request::Model>,
        Option<&space_task_verdict::Model>,
    ),
) -> Result<TaskError, DbErr> {
    let Some(standing) = latest_verdict else {
        return Ok(TaskError::AlreadyDecided(message!(
            messages,
            "request-already-decided-changed",
            task = Value::Text(format_key(KeyKind::Task, task.number)),
            version = Value::Count(result_row.version)
        )));
    };
    let mut names = people_names(transaction, tenant, &[standing.decided_by.to_string()]).await?;
    let decider = names
        .remove(&standing.decided_by.to_string())
        .map(Value::Text);
    let verdict = Value::Text(match standing.verdict.as_str() {
        "accepted" => "accepted".to_owned(),
        "changes_requested" => "returned".to_owned(),
        _ => "declined".to_owned(),
    });
    let request_row = match open_request {
        Some(row) => Some(row.clone()),
        None => {
            PersonRequestRepository::builder()
                .connection(transaction)
                .build()
                .latest_result_for_task_version(task.id, result_row.version)
                .await?
        }
    };
    let detail = match (request_row.and_then(|row| row.number), decider) {
        (Some(number), Some(decider)) => message!(
            messages,
            "request-already-decided-request",
            request = Value::Text(format_key(KeyKind::Request, number)),
            verdict = verdict,
            decider = decider
        ),
        (Some(number), None) => message!(
            messages,
            "request-already-decided-request-former",
            request = Value::Text(format_key(KeyKind::Request, number)),
            verdict = verdict
        ),
        (None, Some(decider)) => message!(
            messages,
            "request-already-decided-result",
            task = Value::Text(format_key(KeyKind::Task, task.number)),
            version = Value::Count(result_row.version),
            verdict = verdict,
            decider = decider
        ),
        (None, None) => message!(
            messages,
            "request-already-decided-result-former",
            task = Value::Text(format_key(KeyKind::Task, task.number)),
            version = Value::Count(result_row.version),
            verdict = verdict
        ),
    };
    Ok(TaskError::AlreadyDecided(detail))
}

async fn persist_verdict(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, result_row, open_request, previous_verdict): (
        &space_task::Model,
        &space_task_result::Model,
        Option<space_person_request::Model>,
        Option<&space_task_verdict::Model>,
    ),
    (request, payload, relay, sequence): (
        &VerdictRequest,
        &PreparedVerdict,
        Option<&RelayContext>,
        i64,
    ),
) -> Result<TaskVerdictOutcome, TaskError> {
    let now = write.now_millis()?;
    let now_db = stored_time(now)?;
    let model = verdict_active_model(caller, task, result_row, payload, (sequence, now_db))?;
    let inserted = TaskVerdictRepository::builder()
        .connection(write.transaction())
        .build()
        .insert(model)
        .await?;
    if let Some(relay) = relay {
        relay
            .record(
                write,
                caller,
                RelayTarget::Result {
                    task,
                    version: result_row.version,
                    request: open_request.as_ref(),
                },
                (None, inserted.id, request.relay_act(), None, None),
            )
            .await
            .map_err(task_relay_error)?;
    }
    let decided = (inserted.id, payload.verdict);
    queue_verdict_arrival(write, caller, (task, result_row), decided, now_db).await?;
    TaskResultRepository::builder()
        .connection(write.transaction())
        .build()
        .set_review(
            result_row.id,
            payload.verdict.as_str(),
            Some(now_db),
            now_db,
        )
        .await?;
    let resolved_request_id = open_request.as_ref().map(|req| req.id);
    if let Some(req) = open_request {
        resolve_open_result_request(write, caller, req, (request, inserted.id, now_db)).await?;
    }
    record_verdict_event(
        write,
        caller,
        (task, result_row, &inserted, previous_verdict),
        (request, resolved_request_id, relay.is_some()),
    );
    let mut updated_result = result_row.clone();
    updated_result.review_state = payload.verdict.as_str().to_owned();
    updated_result.review_changed_at = Some(now_db);
    build_verdict_outcome(
        write.transaction(),
        (write.state(), caller),
        (task, &updated_result),
        (inserted, sequence),
    )
    .await
}

fn verdict_active_model(
    caller: &Caller,
    task: &space_task::Model,
    result_row: &space_task_result::Model,
    payload: &PreparedVerdict,
    (sequence, now_db): (i64, DateTimeWithTimeZone),
) -> Result<space_task_verdict::ActiveModel, TaskError> {
    let (decided_channel, decided_device) = decided_channel_and_device(caller);
    Ok(space_task_verdict::ActiveModel {
        id: Set(primary_key()),
        tenant_id: Set(task.tenant_id),
        space_id: Set(task.space_id),
        task_result_id: Set(result_row.id),
        sequence: Set(sequence),
        verdict: Set(payload.verdict.as_str().to_owned()),
        decided_by: Set(require_stored_id(caller.person_id())?),
        decided_channel: Set(decided_channel.to_owned()),
        decided_device: Set(decided_device),
        own_party: Set(payload.own_party),
        reason: Set(payload.reason.clone()),
        return_tag: Set(payload.return_tag.map(|tag| tag.as_str().to_owned())),
        decline_reason: Set(payload
            .decline_reason
            .map(|reason| reason.as_str().to_owned())),
        decline_of_task_id: Set(payload.decline_of_task_id),
        created_at: Set(now_db),
        updated_at: Set(now_db),
    })
}

async fn queue_verdict_arrival(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, result_row): (&space_task::Model, &space_task_result::Model),
    (verdict_id, verdict): (Uuid, TaskReviewState),
    now: DateTimeWithTimeZone,
) -> Result<(), TaskError> {
    let actor = require_stored_id(caller.person_id())?;
    queue_pursuer_verdict_arrival(
        write,
        caller,
        (task, result_row),
        (verdict_id, verdict, actor),
        now,
    )
    .await?;
    let kind = match verdict {
        TaskReviewState::Accepted => "acceptance",
        // An agent that relayed a return or decline of its own result already knows of it.
        TaskReviewState::ChangesRequested | TaskReviewState::Declined
            if caller.agent_id() == Some(result_row.agent_id) =>
        {
            return Ok(());
        }
        TaskReviewState::ChangesRequested => "return",
        TaskReviewState::Declined => "decline",
        TaskReviewState::Unreviewed => return Ok(()),
    };
    let arrival = NewArrival::acceptance(
        (task.space_id, result_row.agent_id),
        task.id,
        result_row.version,
        actor,
        now,
    );
    write.queue_arrival(
        task.tenant_id,
        NewArrival {
            kind,
            source_id: Some(verdict_id),
            ..arrival
        },
    );
    Ok(())
}

async fn queue_pursuer_verdict_arrival(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, result_row): (&space_task::Model, &space_task_result::Model),
    (verdict_id, verdict, actor): (Uuid, TaskReviewState, Uuid),
    now: DateTimeWithTimeZone,
) -> Result<(), TaskError> {
    if matches!(
        verdict,
        TaskReviewState::Accepted | TaskReviewState::ChangesRequested
    ) && let Some(goal_id) = task.goal_id
        && let Some(pursuit) =
            super::goals::current_plan_pursuer(write.transaction(), goal_id, task.id).await?
        && pursuit.agent_id != result_row.agent_id
        && !(verdict == TaskReviewState::ChangesRequested
            && caller.agent_id() == Some(pursuit.agent_id))
    {
        let kind = if verdict == TaskReviewState::Accepted {
            "acceptance"
        } else {
            "return"
        };
        let arrival = NewArrival::acceptance(
            (task.space_id, pursuit.agent_id),
            task.id,
            result_row.version,
            actor,
            now,
        );
        write.queue_arrival(
            task.tenant_id,
            NewArrival {
                kind,
                source_id: Some(verdict_id),
                ..arrival
            },
        );
    }
    Ok(())
}

async fn resolve_open_result_request(
    write: &mut Write<'_>,
    caller: &Caller,
    mut req: space_person_request::Model,
    (request, verdict_id, now_db): (&VerdictRequest, Uuid, DateTimeWithTimeZone),
) -> Result<(), TaskError> {
    let (decided_channel, decided_device) = decided_channel_and_device(caller);
    req.status = "resolved".into();
    req.decided_by = Some(require_stored_id(caller.person_id())?);
    req.decided_at = Some(now_db);
    req.decided_channel = Some(decided_channel.into());
    req.decided_device = decided_device;
    req.decision_id = Some(verdict_id);
    req.resolution_decision = Some(request.resolution_decision().into());
    req.resolution_option_id = None;
    req.resolution_text = None;
    req.open_task_id = None;
    let saved = PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .update(req.into_active_model().reset_all())
        .await?;
    let (refs, metadata) = event_parts(&saved, "pending");
    write.record_kind_metadata(
        request.operation(),
        REQUEST_RESOLVED,
        &caller.tenant_id,
        (refs, metadata),
    );
    Ok(())
}

fn record_verdict_event(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, result_row, verdict, previous_verdict): (
        &space_task::Model,
        &space_task_result::Model,
        &space_task_verdict::Model,
        Option<&space_task_verdict::Model>,
    ),
    (request, resolved_request_id, is_relay): (&VerdictRequest, Option<Uuid>, bool),
) {
    let reference = verdict_task_ref(task, result_row.version);
    let recipients = vec![result_row.person_id];
    let mut metadata = BTreeMap::from([
        ("before".into(), json!(result_row.review_state)),
        ("after".into(), json!(verdict.verdict)),
        ("recipients".into(), json!(recipients)),
        ("agent".into(), json!(result_row.agent_id)),
        ("decision".into(), json!(verdict.id)),
        ("version_id".into(), json!(result_row.id)),
        ("verdict".into(), json!(verdict.verdict)),
        ("own_party".into(), json!(verdict.own_party)),
    ]);
    if let Some(request_id) = resolved_request_id {
        metadata.insert("request".into(), json!(request_id));
    }
    if is_relay {
        metadata.insert("recorded_for".into(), json!(verdict.decided_by));
        if let Some(agent_id) = caller.agent_id() {
            metadata.insert("relay_agent".into(), json!(agent_id));
        }
        if let Some(sign_in_id) = caller
            .agent_sign_in_id
            .as_deref()
            .and_then(|id| Uuid::parse_str(id).ok())
        {
            metadata.insert("relay_sign_in".into(), json!(sign_in_id));
        }
    }
    if let Some(prev) = previous_verdict {
        metadata.insert("supersedes".into(), json!(prev.id));
    }
    if let Some(tag) = verdict.return_tag.as_deref() {
        metadata.insert("tag".into(), json!(tag));
    }
    if let Some(reason) = verdict.decline_reason.as_deref() {
        metadata.insert("reason".into(), json!(reason));
    }
    if let Some(of_id) = verdict.decline_of_task_id {
        metadata.insert("of".into(), json!(of_id));
    }
    write.record_kind_metadata(
        request.operation(),
        request.event_kind(),
        &caller.tenant_id,
        (vec![reference], metadata),
    );
}

pub(super) fn verdict_task_ref(task: &space_task::Model, version: i64) -> crate::Refs {
    let mut reference = object_refs("task", task.id, Some(task.space_id));
    reference.version = Some(version);
    if let Some(record) = reference.record.as_mut() {
        record.key = Some(format_key(KeyKind::Task, task.number));
    }
    reference
}

async fn build_verdict_outcome(
    transaction: &DatabaseTransaction,
    (state, caller): (&LibraryState, &Caller),
    (task, result_row): (&space_task::Model, &space_task_result::Model),
    (verdict_row, review_revision): (space_task_verdict::Model, i64),
) -> Result<TaskVerdictOutcome, TaskError> {
    let mut built = build_task_verdicts(
        (state, Some(caller)),
        (transaction, &caller.tenant_id),
        VerdictResultMeta {
            task_id: task.id,
            version: result_row.version,
            agent_id: result_row.agent_id,
            task_key: format_key(KeyKind::Task, task.number),
        },
        from_ref(&verdict_row),
    )
    .await?;
    let verdict = built
        .pop()
        .ok_or_else(|| anyhow::anyhow!("Missing built verdict"))?;
    let review = TaskReviewState::try_from(result_row.review_state.as_str())?;
    Ok(TaskVerdictOutcome::builder()
        .outcome("done")
        .task_id(Secret::from(encode_task_id(task.random_id)))
        .key(format_key(KeyKind::Task, task.number))
        .short_link(super::short_links::short_link(
            state.settings(),
            super::short_links::LinkKind::Task,
            &task.link_token,
        ))
        .title(task.title.clone())
        .version(result_row.version)
        .review(review)
        .review_words(review.group_words())
        .review_revision(review_revision)
        .verdict(verdict)
        .build())
}

#[derive(Clone, Debug)]
pub(super) struct VerdictResultMeta {
    pub task_id: Uuid,
    pub version: i64,
    pub agent_id: Uuid,
    pub task_key: String,
}

pub(super) struct VerdictRelayContext<'a> {
    pub row: &'a space_request_relay::Model,
    pub built: RequestRelay,
    pub bare_name: String,
}

pub(super) async fn readable_duplicates(
    state: &LibraryState,
    transaction: &DatabaseTransaction,
    caller: Option<&Caller>,
    verdicts: &[space_task_verdict::Model],
) -> anyhow::Result<HashMap<Uuid, ParentTask>> {
    let task_ids: Vec<_> = verdicts
        .iter()
        .filter_map(|row| row.decline_of_task_id)
        .collect();
    let rows = TaskRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(&task_ids)
        .await?;
    readable_tasks(state, transaction, caller, &rows).await
}

pub(super) async fn build_task_verdicts(
    (state, caller): (&LibraryState, Option<&Caller>),
    (transaction, tenant): (&DatabaseTransaction, &str),
    meta: VerdictResultMeta,
    rows: &[space_task_verdict::Model],
) -> Result<Vec<TaskVerdict>, TaskError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let mut result_meta = HashMap::new();
    for row in rows {
        result_meta.insert(row.task_result_id, meta.clone());
    }
    let mut grouped =
        build_verdicts_by_result((state, caller), (transaction, tenant), &result_meta, rows)
            .await?;
    let mut all = Vec::new();
    for (_, list) in grouped.drain() {
        all.extend(list);
    }
    all.sort_unstable_by_key(|item| item.sequence);
    Ok(all)
}

pub(super) async fn build_verdicts_by_result(
    (state, caller): (&LibraryState, Option<&Caller>),
    (transaction, tenant): (&DatabaseTransaction, &str),
    result_meta: &HashMap<Uuid, VerdictResultMeta>,
    rows: &[space_task_verdict::Model],
) -> Result<HashMap<Uuid, Vec<TaskVerdict>>, TaskError> {
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let verdict_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let relays: HashMap<Uuid, space_request_relay::Model> = RequestRelayRepository::builder()
        .connection(transaction)
        .build()
        .by_ids(require_stored_id(tenant)?, &verdict_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let (agents, bare_agents) = verdict_agent_names(transaction, caller, &relays).await?;
    let mut not_me = verdict_not_me(
        (state, caller),
        (transaction, tenant),
        result_meta,
        rows,
        &relays,
    )
    .await?;
    let (names, former) =
        verdict_people_names(transaction, (tenant, caller.is_none()), rows, &relays).await?;
    let tasks = readable_duplicates(state, transaction, caller, rows).await?;
    let mut by_result: HashMap<Uuid, Vec<TaskVerdict>> = HashMap::new();
    for row in rows {
        let meta = result_meta
            .get(&row.task_result_id)
            .ok_or_else(|| anyhow::anyhow!("Missing result metadata for verdict"))?;
        let relay = relays
            .get(&row.id)
            .map(|relay| {
                build_verdict_relay(relay, meta, (&names, &former), (&agents, &bare_agents))
            })
            .transpose()?;
        let result_id = row.task_result_id;
        let mut built = verdict_from_row(row, meta.version, (&names, &former), &tasks, relay)?;
        built.not_me = not_me.remove(&row.id);
        by_result.entry(result_id).or_default().push(built);
    }
    Ok(by_result)
}

type AgentNames = HashMap<Uuid, String>;

async fn verdict_agent_names(
    transaction: &DatabaseTransaction,
    caller: Option<&Caller>,
    relays: &HashMap<Uuid, space_request_relay::Model>,
) -> Result<(AgentNames, AgentNames), DbErr> {
    let space_ids: Vec<Uuid> = relays
        .values()
        .map(|row| row.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let agents = if space_ids.is_empty() {
        HashMap::new()
    } else {
        agent_names_for_reader(transaction, &space_ids, caller).await?
    };
    let bare_agents = if caller.is_some_and(qualifies_for_caller) && !space_ids.is_empty() {
        agent_names(transaction, &space_ids).await?
    } else {
        agents.clone()
    };
    Ok((agents, bare_agents))
}

async fn verdict_not_me(
    (state, caller): (&LibraryState, Option<&Caller>),
    (transaction, tenant): (&DatabaseTransaction, &str),
    result_meta: &HashMap<Uuid, VerdictResultMeta>,
    rows: &[space_task_verdict::Model],
    relays: &HashMap<Uuid, space_request_relay::Model>,
) -> Result<HashMap<Uuid, NotMe>, TaskError> {
    let Some(caller) = caller.filter(|caller| !caller.is_agent()) else {
        return Ok(HashMap::new());
    };
    let pairs: Vec<_> = rows
        .iter()
        .filter_map(|row| {
            let relay = relays.get(&row.id)?;
            if caller.person_id() != relay.person_id.to_string() {
                return None;
            }
            let decision_id = row.id;
            let target = if let Some(request_id) = relay.request_id {
                DecisionTarget::Request {
                    request_id,
                    decision_id,
                }
            } else {
                let task_id = result_meta.get(&row.task_result_id)?.task_id;
                DecisionTarget::Task {
                    task_id,
                    decision_id,
                }
            };
            Some((row.id, target))
        })
        .collect();
    let targets: Vec<_> = pairs.iter().map(|(_, target)| *target).collect();
    let mut states = read_not_me_states(
        transaction,
        require_stored_id(tenant)?,
        require_stored_id(caller.person_id())?,
        &targets,
        state.settings(),
    )
    .await
    .map_err(|error| TaskError::Internal(error.into()))?;
    Ok(pairs
        .into_iter()
        .filter_map(|(id, target)| match states.remove(&target) {
            Some(NotMeRead::State(state)) => Some((id, *state)),
            _ => None,
        })
        .collect())
}

async fn verdict_people_names(
    transaction: &DatabaseTransaction,
    (tenant, export): (&str, bool),
    rows: &[space_task_verdict::Model],
    relays: &HashMap<Uuid, space_request_relay::Model>,
) -> Result<(HashMap<String, String>, HashSet<String>), DbErr> {
    let mut person_ids: Vec<Uuid> = rows
        .iter()
        .map(|row| row.decided_by)
        .chain(
            relays
                .values()
                .flat_map(|relay| [Some(relay.person_id), relay.voided_by])
                .flatten(),
        )
        .collect();
    person_ids.sort_unstable();
    person_ids.dedup();
    if !export {
        let key_ids: Vec<String> = person_ids.iter().map(Uuid::to_string).collect();
        return names_and_former(transaction, tenant, &key_ids).await;
    }
    let loaded = load_export_people(transaction, tenant, person_ids).await?;
    let mut names = HashMap::with_capacity(loaded.len());
    let mut former = HashSet::new();
    for (id, (name, is_former)) in loaded {
        if is_former {
            former.insert(id.clone());
        }
        names.insert(id, name);
    }
    Ok((names, former))
}

fn build_verdict_relay<'a>(
    relay: &'a space_request_relay::Model,
    meta: &VerdictResultMeta,
    (names, former): (&HashMap<String, String>, &HashSet<String>),
    (agents, bare_agents): (&HashMap<Uuid, String>, &HashMap<Uuid, String>),
) -> Result<VerdictRelayContext<'a>, DbErr> {
    let name = agent_name(agents, relay.agent_id)?;
    let bare_name = agent_name(bare_agents, relay.agent_id)?;
    let sponsor_id = relay.person_id.to_string();
    let sponsor_name = names
        .get(&sponsor_id)
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing relay sponsor name".into()))?;
    let attribution = (meta.agent_id == relay.agent_id)
        .then(|| format!("relayed by {bare_name}, which made {}", meta.task_key));
    let built = build_request_relay(
        relay,
        name,
        PersonRequestPerson {
            former: former.contains(&sponsor_id),
            id: sponsor_id,
            name: sponsor_name,
        },
        None,
        attribution,
    );
    Ok(VerdictRelayContext {
        row: relay,
        built,
        bare_name,
    })
}

fn verdict_person(
    (names, former): (&HashMap<String, String>, &HashSet<String>),
    id: Uuid,
    label: &str,
) -> Result<TaskVerdictPerson, DbErr> {
    let id = id.to_string();
    let name = names
        .get(&id)
        .cloned()
        .ok_or_else(|| DbErr::Type(format!("Missing {label} person name")))?;
    let is_former = former.contains(&id);
    Ok(TaskVerdictPerson {
        id,
        name,
        former: is_former,
    })
}

pub(super) fn verdict_from_row(
    row: &space_task_verdict::Model,
    version: i64,
    people: (&HashMap<String, String>, &HashSet<String>),
    tasks: &HashMap<Uuid, ParentTask>,
    relay: Option<VerdictRelayContext<'_>>,
) -> Result<TaskVerdict, DbErr> {
    let verdict = TaskReviewState::try_from(row.verdict.as_str())?;
    let by = verdict_person(people, row.decided_by, "verdict decider")?;
    let tag = row
        .return_tag
        .as_deref()
        .map(TaskReturnTag::try_from)
        .transpose()
        .map_err(|error| DbErr::Type(error.to_string()))?;
    let decline_reason = row
        .decline_reason
        .as_deref()
        .map(TaskDeclineReason::try_from)
        .transpose()
        .map_err(|error| DbErr::Type(error.to_string()))?;
    let decline_of = row
        .decline_of_task_id
        .and_then(|id| tasks.get(&id).cloned());
    let channel = verdict_channel(row, relay.as_ref());
    let voided_by = relay
        .as_ref()
        .and_then(|relay| relay.row.voided_by)
        .map(|id| verdict_person(people, id, "voided_by"))
        .transpose()?;
    let shown_by = former_person_name(&by.name, by.former);
    let mut words = format_verdict_words(
        verdict,
        version,
        (&by.name, &shown_by),
        row.own_party,
        (decline_reason, decline_of.as_ref()),
    );
    append_take_back(&mut words, voided_by.as_ref());
    Ok(TaskVerdict {
        id: row.id.to_string(),
        sequence: row.sequence,
        version,
        verdict,
        by,
        at: wire_time(row.created_at),
        channel: channel.message().english(),
        channel_code: Some(channel.code().to_owned()),
        channel_values: channel.values(),
        own_party: row.own_party,
        words,
        reason: row.reason.clone(),
        tag,
        decline_reason,
        decline_of,
        relay: relay.map(|relay| relay.built),
        voided_by,
        not_me: None,
    })
}

fn verdict_channel(
    row: &space_task_verdict::Model,
    relay: Option<&VerdictRelayContext<'_>>,
) -> DecisionChannel {
    relay.map_or_else(
        || {
            let channel = Some(row.decided_channel.as_str());
            DecisionChannel::stored(channel, row.decided_device.as_deref(), None)
        },
        |relay| DecisionChannel::relayed(relay.row, &relay.bare_name),
    )
}

pub(crate) fn format_verdict_words(
    verdict: TaskReviewState,
    version: i64,
    (by_name, shown_by): (&str, &str),
    own_party: bool,
    decline: (Option<TaskDeclineReason>, Option<&ParentTask>),
) -> String {
    match verdict {
        TaskReviewState::Accepted if own_party => {
            format!("accepted v{version} by {shown_by} · {by_name}'s own agent's work")
        }
        TaskReviewState::Accepted => format!("accepted v{version} by {shown_by}"),
        TaskReviewState::ChangesRequested => format!("{shown_by} returned v{version}"),
        TaskReviewState::Declined => decline_category(decline.0, decline.1).map_or_else(
            || "declined".to_owned(),
            |detail| format!("declined: {detail}"),
        ),
        TaskReviewState::Unreviewed => "unreviewed".to_owned(),
    }
}

pub(super) fn decline_category(
    reason: Option<TaskDeclineReason>,
    target: Option<&ParentTask>,
) -> Option<String> {
    Some(match reason? {
        TaskDeclineReason::Duplicate => target.map_or_else(
            || "duplicate".to_owned(),
            |target| format!("duplicate of {}", target.key),
        ),
        TaskDeclineReason::NotNeeded => "not needed".to_owned(),
        TaskDeclineReason::WrongApproach => "wrong approach".to_owned(),
    })
}

fn append_take_back(words: &mut String, voided_by: Option<&TaskVerdictPerson>) {
    if let Some(voided) = voided_by {
        if !words.is_empty() {
            words.push_str(" · ");
        }
        let name = former_person_name(&voided.name, voided.former);
        words.push_str(&format!("taken back by {name} (Not me)"));
    }
}
