use crate::{LibrarySettings, TextSettings};
use chrono::{DateTime, Utc};
use std::collections::BTreeSet;
use std::fmt::Display;
use std::future::Future;
use std::pin::Pin;
use std::slice::from_ref;

use lorebay_http::{ApiTime, present};
use lorebay_messages::{Catalogs, Message, Value as MessageValue, message};
use lorebay_types::{Secret, sha256_hex};
use sea_orm::sea_query::LockType;
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_waiting_list::audience_refusal;
use super::control_members::resolve_member_ids;
use super::control_operations::{
    self, ControlOperation, ControlRequest, OwnSubject, ResolveAsk, ResolvedAsk,
};
use super::key::{KeyKind, format_key};
use super::latest_results::allowed_space_files;
use super::people::people_names;
use super::person_request_list::effective_requests;
use super::person_requests::{add_control_target, is_asking_agent, person_request_result};
use super::previews::readable_versions;
use super::request_decide::{
    end_offers, is_task_holding_caller, live_database_now, named_request, request_event,
};
use super::request_routing::{
    caller_error, lock_caller, lock_caller_for_people_change, lock_request_space,
};
use super::short_links::{LinkKind, request_short_link, reserve_link_token};
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, WRITE_ROLES, check_active_person, check_space,
    tenant_space,
};
use super::space_state::{HeldRequest, SpaceEntry, open_space};
use super::spaces::space_address;
use super::stored::stored_time;
use super::stored::{require_stored_id, stored_id};
use super::stored_reason::{HostWordsColumn, StoredText, TextKey, canonical_json};
use super::task_access::{TaskAccessError, TaskStateHint, resolve_task};
use super::task_leases::put_down;
use super::{PersonRequest, PersonRequestError, PersonRequestStatus, StepUpWait, agent_only};
use crate::entity::{space, space_goal, space_person_request, space_task};
use crate::messages;
use crate::operation::OperationAccess;
use crate::repository::PinLockRepository;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, GoalPursuitRepository, GoalRepository,
    MemberRepository, PersonRepository, PersonRequestRepository, SpaceRepository,
    SpaceSlugRepository, TaskRepository,
};
use crate::{
    ActorChannel, CallContext, CallTarget, Caller, CallerError, HostRequestKind, LibraryState,
    RequestAudience, RequestForm, RequestWordClass, ServerWordPlace, ServerWordsInput, TargetKind,
    TextSanitizer, Write, WriteOperation, WriteSubject, lock_tenant_for_write, space_of_target,
};

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct AskQuestionOption {
    pub label: String,
    #[serde(default)]
    #[builder(default = false)]
    pub recommended: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct IfNoAnswer {
    pub text: String,
    pub by: ApiTime,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct ApprovalValue {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct OfferTask {
    pub task_id: Secret<String>,
    pub to: String,
    #[builder(default = None)]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct AskQuestion {
    #[serde(default, deserialize_with = "present")]
    #[builder(default = None, setter(strip_option))]
    pub to: Option<String>,
    pub question: String,
    #[serde(default)]
    #[builder(default = Vec::new())]
    pub options: Vec<AskQuestionOption>,
    #[builder(default = None)]
    pub why: Option<String>,
    #[builder(default = None)]
    pub meanwhile: Option<String>,
    #[builder(default = None)]
    pub if_no_answer: Option<IfNoAnswer>,
    #[builder(default = None)]
    pub task_id: Option<Secret<String>>,
    #[serde(default)]
    #[builder(default = false)]
    pub wait: bool,
    #[serde(default)]
    #[builder(default = None, setter(strip_option))]
    pub check: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder, ToSchema)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct AskApprovalFile {
    /// The file's UUID in the request's space.
    pub id: String,
    /// Optional version UUID to pin; omit to pin the latest live completed version.
    #[serde(default)]
    #[builder(default = None, setter(strip_option))]
    #[schema(nullable = false)]
    pub version_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct AskApproval {
    #[builder(default = None)]
    pub goal: Option<String>,
    #[builder(default = None)]
    pub gate: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[builder(default = None, setter(strip_option))]
    pub to: Option<String>,
    pub action: String,
    #[serde(default)]
    #[builder(default = Vec::new())]
    pub values: Vec<ApprovalValue>,
    #[serde(default)]
    #[builder(default = None, setter(strip_option))]
    pub file: Option<AskApprovalFile>,
    #[builder(default = None)]
    pub meanwhile: Option<String>,
    #[builder(default = None)]
    pub task_id: Option<Secret<String>>,
    #[serde(default)]
    #[builder(default = None, setter(strip_option))]
    pub check: Option<String>,
}

/// An agent's ask for a change only its person makes, such as `change_space`; their approval makes it.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(deny_unknown_fields)]
pub struct AskControlOperation {
    pub operation: String,
    /// The operation's own inputs, without the space.
    #[serde(default)]
    #[builder(default = Map::new())]
    pub arguments: Map<String, Value>,
}

impl AskControlOperation {
    /// Whether only a person asks for this, so that any member's agent is refused.
    pub fn is_person_only(&self) -> bool {
        control_operations::is_person_only(&self.operation)
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AskedRequest {
    pub request: PersonRequest,
    pub say: Option<String>,
    /// The web address returned with the request.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inbox: Option<String>,
    pub removed: Vec<String>,
}

/// A Host request text supplied either as a catalog message or as plain authored text.
#[derive(Clone, Debug)]
pub enum RequestText {
    Coded { code: String, words: Message },
    Plain(String),
}

impl RequestText {
    pub fn coded(code: impl Into<String>, words: Message) -> Self {
        Self::Coded {
            code: code.into(),
            words,
        }
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self::Plain(text.into())
    }
}

impl From<String> for RequestText {
    fn from(value: String) -> Self {
        Self::Plain(value)
    }
}

impl From<&str> for RequestText {
    fn from(value: &str) -> Self {
        Self::Plain(value.to_owned())
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AskHostTarget {
    pub kind: String,
    pub id: String,
    pub title: RequestText,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostApprovalValue {
    pub name: RequestText,
    pub value: RequestText,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostQuestionOption {
    pub label: RequestText,
    #[builder(default = false)]
    pub recommended: bool,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HostIfNoAnswer {
    pub text: RequestText,
    pub by: ApiTime,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AskHostRequest {
    pub kind: String,
    #[builder(default = None)]
    pub space: Option<String>,
    pub to: String,
    #[builder(default = None)]
    pub target: Option<AskHostTarget>,
    pub words: HostRequestWords,
    #[builder(default = None)]
    pub task_id: Option<Secret<String>>,
    #[builder(default = None)]
    pub blocking: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum HostRequestWords {
    Approval {
        action: RequestText,
        values: Vec<HostApprovalValue>,
        meanwhile: Option<RequestText>,
    },
    Question {
        question: RequestText,
        options: Vec<HostQuestionOption>,
        why: Option<RequestText>,
        meanwhile: Option<RequestText>,
        if_no_answer: Option<HostIfNoAnswer>,
    },
}

/// Opens a registered host kind inside the host's write transaction.
pub async fn ask_request(
    write: &mut Write<'_>,
    caller: &Caller,
    input: AskHostRequest,
) -> Result<AskedRequest, PersonRequestError> {
    let kind = write
        .state()
        .settings()
        .request_kinds
        .get(&input.kind)
        .ok_or_else(|| {
            invalid(
                "kind",
                message!(messages, "core-validation-failed-kind-unregistered"),
            )
        })?
        .clone();
    let operation = asked_operation(kind.form(), &input.words)?;
    check_people_change(kind.as_ref(), input.space.as_deref())?;
    let target = input
        .space
        .as_deref()
        .map_or(CallTarget::None, CallTarget::Space);
    write.begin_operation(caller, operation, target).await??;
    carry_kind(write, caller, &input).await?;
    open_host_request(write, caller, input, (kind.as_ref(), operation)).await
}

pub(super) async fn open_host_request(
    write: &mut Write<'_>,
    caller: &Caller,
    input: AskHostRequest,
    (kind, operation): (&dyn HostRequestKind, WriteOperation),
) -> Result<AskedRequest, PersonRequestError> {
    let (mut row, task) = match input.space.as_deref() {
        Some(space) => opening(
            write,
            caller,
            space,
            (AskRecipient::Named(Some(&input.to)), input.task_id.as_ref()),
            (kind.form().as_str(), None),
        )
        .await
        .map(|(row, task, _, _)| (row, task))?,
        None => opening_in_tenant(write, caller, (&input.to, input.task_id.as_ref()), kind).await?,
    };
    let limits = write.state().settings().core.texts.clone();
    let catalogs = write.state().settings().catalogs.clone();
    let mut cleaner = prepare_host_words(&mut row, input.words, &limits, &catalogs)?;
    let blocking = input.blocking.unwrap_or_else(|| kind.blocking());
    row.blocking = blocking
        && task
            .as_ref()
            .is_none_or(|task| is_task_holding_caller(caller, task));
    // Host targets have no Core version and use version 1 even when linked to a task.
    row.target_version = 1;
    row.host_kind = Some(input.kind);
    if let Some(target) = input.target {
        validate_host_target_kind(&target.kind)?;
        let stored_target = encode_host_target(target, &mut cleaner, &limits, &catalogs)?;
        row.host_target_kind = Some(
            stored_target["kind"]
                .as_str()
                .unwrap_or_default()
                .to_owned(),
        );
        row.host_target = Some(stored_target);
    }
    persist_ask(write, caller, row, operation, cleaner).await
}

pub async fn ask_question(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: AskQuestion,
) -> Result<AskedRequest, PersonRequestError> {
    write_question(
        write,
        caller,
        space,
        input,
        (WriteOperation::AskQuestion, None),
    )
    .await
}

/// Opens a non-blocking question for a task's agent sponsor, including a Waiting task for an unpicked suggestion's author.
pub async fn ask_task_sponsor(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    task: &Secret<String>,
    (words, expected): (String, Option<(Uuid, Uuid)>),
) -> Result<AskedRequest, PersonRequestError> {
    caller.person()?;
    let input = AskQuestion::builder()
        .question(words)
        .task_id(Some(task.clone()))
        .build();
    write_question(
        write,
        caller,
        space,
        input,
        (
            WriteOperation::AskSponsor,
            Some(AskRecipient::TaskSponsor(expected)),
        ),
    )
    .await
}

/// Opens a question for the sponsor of an agent pursuing or holding work under the goal.
pub async fn ask_goal_sponsor(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    goal: &str,
    (agent, words): (&str, String),
) -> Result<AskedRequest, PersonRequestError> {
    caller.person()?;
    write_question(
        write,
        caller,
        space,
        AskQuestion::builder().question(words).build(),
        (
            WriteOperation::AskSponsor,
            Some(AskRecipient::GoalSponsor { goal, agent }),
        ),
    )
    .await
}

/// Offers a task to another active contributor or above, putting down the caller's claim first.
pub async fn offer_task(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: OfferTask,
) -> Result<AskedRequest, PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::AskQuestion,
            CallTarget::Space(space),
        )
        .await??;
    if stored_id(&input.to).is_some() && stored_id(&input.to) == stored_id(caller.person_id()) {
        return Err(invalid(
            "to",
            message!(messages, "core-validation-failed-offer-self"),
        ));
    }
    let (authorized, (recipient, _), goal, task) = open_ask(
        write,
        caller,
        space,
        (AskRecipient::Named(Some(&input.to)), Some(&input.task_id)),
    )
    .await?;
    let mut task = task.ok_or(TaskAccessError::NotFound)?;
    let limits = write.state().settings().core.texts.clone();
    let task_key = format_key(KeyKind::Task, task.number);
    let (note, mut cleaner) = clean_offer_note(&task_key, input.note, &limits)?;
    if goal.is_some_and(|goal| goal.state != "active") {
        return Err(TaskAccessError::invalid_state(task.state, TaskStateHint::GoalInactive).into());
    }
    match task.state.as_str() {
        "working" | "waiting" => {
            put_down(write, caller, &mut task)
                .await
                .map_err(offer_task_error)?;
        }
        "planned" => {}
        _ => return Err(TaskAccessError::StateInvalid(task.state).into()),
    }
    withdraw_prior_offers(write, caller, &task, &task_key).await?;
    let space_id = authorized.space.id.to_string();
    let (number, link_token) = next_identifiers(write, &space_id).await?;
    // A different server may have recorded the task's last state change.
    let offered_at = stored_time(write.now_millis()?)?.max(task.state_changed_at);
    let mut row = new_request(
        caller,
        (Some(authorized.space.id), Some(number), link_token),
        ("question", Some(&task)),
        recipient,
        offered_at.to_utc(),
    )?;
    let ask = offer_question(&task_key, recipient, note);
    prepare_question_with(
        &mut row,
        ask,
        &mut cleaner,
        ("question", "note"),
        (&limits, None),
    )?;
    row.take_option_id = first_option_id(&row);
    persist_ask(write, caller, row, WriteOperation::AskQuestion, cleaner).await
}

async fn withdraw_prior_offers(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    task_key: &str,
) -> Result<(), PersonRequestError> {
    let offered_again = crate::StoredReason::coded(
        "request_withdrawn.offered_again",
        message!(
            messages,
            "request-withdrawn-offered-again",
            task = MessageValue::Text(task_key.to_owned())
        ),
    );
    end_offers(write, caller, task, ("offered_again", &offered_again)).await?;
    Ok(())
}

fn clean_offer_note(
    task_key: &str,
    mut note: Option<String>,
    limits: &TextSettings,
) -> Result<(Option<String>, TextSanitizer), PersonRequestError> {
    let mut cleaner = TextSanitizer::new();
    let location = format!("{task_key}'s offer");
    clean_optional(&mut cleaner, &mut note, &location, "note", limits.title)?;
    check_why_line(note.as_deref(), "note")?;
    Ok((note, cleaner))
}

fn offer_question(task_key: &str, recipient: Uuid, note: Option<String>) -> AskQuestion {
    AskQuestion {
        to: Some(recipient.to_string()),
        question: message!(
            messages,
            "core-offer-question",
            task = MessageValue::Text(task_key.to_owned())
        )
        .english(),
        options: vec![
            AskQuestionOption {
                label: message!(messages, "core-offer-take").english(),
                recommended: false,
            },
            AskQuestionOption {
                label: message!(messages, "core-offer-decline").english(),
                recommended: false,
            },
        ],
        why: note,
        meanwhile: None,
        if_no_answer: None,
        task_id: None,
        wait: false,
        check: None,
    }
}

fn offer_task_error(error: super::TaskError) -> PersonRequestError {
    match error {
        super::TaskError::Access(access) => access.into(),
        other => anyhow::Error::from(other).into(),
    }
}

fn first_option_id(row: &space_person_request::Model) -> Option<Uuid> {
    row.options
        .as_ref()?
        .as_array()?
        .first()?
        .get("id")?
        .as_str()
        .and_then(stored_id)
}

pub async fn ask_approval(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: AskApproval,
) -> Result<AskedRequest, PersonRequestError> {
    caller.agent()?;
    write
        .begin_operation(
            caller,
            WriteOperation::AskApproval,
            CallTarget::Space(space),
        )
        .await??;
    let (mut row, task, _, check_id) = opening(
        write,
        caller,
        space,
        (AskRecipient::Approval(&input), input.task_id.as_ref()),
        ("approval", input.check.as_deref()),
    )
    .await?;
    let file = match row.space_id {
        Some(space_id) => {
            resolve_approval_file(write, caller, space_id, input.file.as_ref()).await?
        }
        None if input.file.is_some() => return Err(PersonRequestError::NotFound),
        None => None,
    };
    if let Some(stored) = file {
        row.details = Some(serde_json::to_value(stored).map_err(anyhow::Error::from)?);
    }
    let cleaner = prepare_approval(
        &mut row,
        input,
        &write.state().settings().core.texts,
        check_id,
    )?;
    row.blocking = row.gate.is_some()
        || task
            .as_ref()
            .is_some_and(|task| is_task_holding_caller(caller, task));
    persist_ask(write, caller, row, WriteOperation::AskApproval, cleaner).await
}

/// Resolves a keyed member-change approval's space, person, and optional agent IDs after checking
/// the agent's write access, the refreshed approver's role, and the Host policy.
pub async fn resolve_control_member_ask(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    input: AskControlOperation,
) -> Result<(Uuid, Uuid, Option<Uuid>), PersonRequestError> {
    caller.agent()?;
    let control = control_operations::asked(state.settings(), &input.operation)?;
    state
        .run_read(
            caller,
            WriteOperation::AskApproval,
            CallTarget::Space(space),
            async |handle| {
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, WRITE_ROLES).await?;
                let tx = handle.transaction();
                let person = Caller {
                    agent: None,
                    agent_sign_in_id: None,
                    channel: Some(ActorChannel::Web),
                    ..caller.clone()
                };
                let approver = state
                    .read_caller(tx, &person)
                    .await
                    .map_err(caller_error)?
                    .ok_or(PersonRequestError::NotFound)?;
                let space_id_str = authorized.space.id.to_string();
                let target = CallTarget::Space(&space_id_str);
                let named = space_of_target(tx, &approver, target).await?;
                let call = CallContext::builder()
                    .caller(&approver)
                    .operation(control.operation())
                    .target(target)
                    .space(named.as_ref())
                    .build();
                state.allow_caller_policy(tx, &call).await??;
                let (person_id, agent_id) = resolve_member_ids(
                    handle,
                    &approver,
                    authorized.space.id,
                    &input.operation,
                    input.arguments,
                )
                .await?;
                Ok((authorized.space.id, person_id, agent_id))
            },
        )
        .await
}

/// Raises the Approval that makes the change once the agent's person approves it; changes nothing.
///
/// Refuses an operation that person may not make themselves.
pub async fn ask_control_operation(
    write: &mut Write<'_>,
    caller: &Caller,
    space: Option<&str>,
    input: AskControlOperation,
) -> Result<AskedRequest, PersonRequestError> {
    caller.agent()?;
    if input.is_person_only() {
        return match space {
            Some(space) => refuse_person_only(write, caller, space).await,
            None => Err(CallerError::PersonRequired.into()),
        };
    }
    let control = control_operations::asked(write.state().settings(), &input.operation)?;
    if control.in_space() != space.is_some() {
        return Err(invalid(
            "space_id",
            agent_only("The operation needs a space only when it acts in one."),
        ));
    }
    // Entitlements answers once, after the arguments are resolved.
    let unresolved = WriteSubject::ControlOperation {
        operation: control.operation(),
        subject: None,
    };
    write
        .begin_operation_on(
            caller,
            WriteOperation::AskApproval,
            space.map_or(CallTarget::None, CallTarget::Space),
            Some(unresolved),
        )
        .await??;
    if let Some(space) = space {
        control.refuse_asker(write, caller, space).await?;
        if control.operation() == WriteOperation::DeleteFile {
            lock_delete_file_ask(write, caller, space).await?;
        }
    }
    let authorized = match space {
        Some(space) => Some(lock_request_space(write, caller, space, WRITE_ROLES).await?),
        None => {
            lock_caller_for_people_change(write, caller).await?;
            PersonRepository::builder()
                .connection(write.transaction())
                .build()
                .share_ids(&caller.tenant_id, &[caller.person_id().to_owned()])
                .await?;
            check_active_person(write.handle(), caller).await?;
            None
        }
    };
    let (row, cleaner) = control_approval(
        write,
        caller,
        (control.as_ref(), authorized.as_ref()),
        input,
    )
    .await?;
    persist_ask(write, caller, row, WriteOperation::AskApproval, cleaner).await
}

async fn lock_delete_file_ask(
    write: &Write<'_>,
    caller: &Caller,
    space: &str,
) -> Result<(), PersonRequestError> {
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (space, _) = tenant_space(write.transaction(), caller, space).await?;
    PinLockRepository(write.transaction())
        .lock(space.tenant_id, space.id)
        .await?;
    Ok(())
}

/// Judges the space first: an archived one gives its own refusal.
async fn refuse_person_only(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
) -> Result<AskedRequest, PersonRequestError> {
    write
        .begin_operation(
            caller,
            WriteOperation::AskApproval,
            CallTarget::Space(space),
        )
        .await??;
    // Any member hears that only a person asks this, as their direct call does.
    lock_request_space(write, caller, space, READ_ROLES).await?;
    Err(CallerError::PersonRequired.into())
}

async fn control_approval(
    write: &mut Write<'_>,
    caller: &Caller,
    (control, authorized): (&dyn ControlOperation, Option<&AuthorizedSpace>),
    input: AskControlOperation,
) -> Result<(space_person_request::Model, TextSanitizer), PersonRequestError> {
    let space_id = authorized.map(|found| found.space.id);
    let person = Caller {
        agent: None,
        agent_sign_in_id: None,
        channel: Some(ActorChannel::Web),
        ..caller.clone()
    };
    let asked = Value::Object(input.arguments.clone());
    let approver =
        control_operations::authorize(write, control, &person, (space_id, &asked)).await?;
    if let Some(found) = authorized {
        let settings = write.state().settings();
        let held = HeldRequest::of(settings, Some(control.name()), Some(&asked), None);
        write.carry_request(found.space.id, held);
        open_space(write, found.space.id, SpaceEntry::Target(found.role)).await?;
    }
    let place = control_place_name(write, caller, authorized).await?;
    let ask = ResolveAsk::builder()
        .tenant_kind(caller.tenant_kind)
        .space(space_id)
        .space_name(place.as_str())
        .asker(Some(caller))
        .approver(&approver)
        .arguments(input.arguments)
        .build();
    let resolved = control.resolve(write, ask).await?;
    let space = space_id.map(|id| id.to_string());
    limit_control_ask(write, caller, (control, &resolved), space.as_deref()).await?;
    let short_link_tries = write.state().settings().core.short_link_tries;
    let (number, link_token) = match space.as_deref() {
        Some(space) => {
            let (number, token) = next_identifiers(write, space).await?;
            (Some(number), token)
        }
        None => (
            None,
            reserve_link_token(write.transaction(), LinkKind::Request, short_link_tries).await?,
        ),
    };
    let mut row = new_request(
        caller,
        (space_id, number, link_token),
        ("approval", None),
        require_stored_id(caller.person_id())?,
        stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc),
    )?;
    row.operation = Some(control.name().into());
    let removed = prepare_control_words(&mut row, resolved)?;
    Ok((row, removed))
}

async fn control_place_name(
    write: &Write<'_>,
    caller: &Caller,
    authorized: Option<&AuthorizedSpace>,
) -> Result<String, PersonRequestError> {
    if let Some(found) = authorized {
        return Ok(found.space.name.clone());
    }
    Ok(
        super::tenants_by_id(write.transaction(), from_ref(&caller.tenant_id))
            .await
            .map_err(anyhow::Error::from)?
            .remove(&caller.tenant_id)
            .ok_or(PersonRequestError::NotFound)?
            .name,
    )
}

async fn limit_control_ask(
    write: &Write<'_>,
    caller: &Caller,
    (control, resolved): (&dyn ControlOperation, &ResolvedAsk),
    space: Option<&str>,
) -> Result<(), PersonRequestError> {
    if resolved.limited {
        let own = resolved.subject.as_ref().map(OwnSubject::subject);
        let subject = WriteSubject::ControlOperation {
            operation: control.operation(),
            subject: own.as_ref(),
        };
        write
            .allow_write(caller, WriteOperation::AskApproval, space, Some(subject))
            .await??;
    }
    Ok(())
}

pub(super) fn clean_control_words(
    removed: &mut TextSanitizer,
    prompt: &mut String,
    values: &mut [ApprovalValue],
    location: &str,
) {
    removed.clean(prompt, location);
    for value in values {
        removed.clean(&mut value.name, location);
        removed.clean(&mut value.value, location);
    }
}

fn prepare_control_words(
    row: &mut space_person_request::Model,
    resolved: ResolvedAsk,
) -> Result<TextSanitizer, PersonRequestError> {
    let mut removed = resolved.removed;
    let label = row.number.map_or_else(
        || "the request".to_owned(),
        |number| format_key(KeyKind::Request, number),
    );
    let location = format!("{label}'s approval");
    let mut prompt = resolved.prompt;
    let mut values = resolved.values;
    clean_control_words(&mut removed, &mut prompt, &mut values, &location);
    row.arguments = Some(resolved.arguments);
    if resolved.concerns_person {
        let change = ApprovalValue {
            name: "Change".into(),
            value: prompt,
        };
        values.insert(0, change);
        row.details = Some(serde_json::to_value(&values).map_err(anyhow::Error::from)?);
        values.clear();
        row.prompt = Some(message!(messages, "core-request-private-change").english());
    } else {
        row.prompt = Some(prompt);
    }
    row.values = Some(serde_json::to_value(values).map_err(anyhow::Error::from)?);
    Ok(removed)
}

/// Returns the canonical Inbox destination for a namespace.
pub(crate) fn inbox_destination(web_base: &str, namespace_id: &str) -> String {
    format!(
        "{}/inbox?namespace={namespace_id}",
        web_base.trim_end_matches('/')
    )
}

/// Opens one request of no space in an Inbox address.
pub(crate) fn inbox_with_request(inbox: &str, request: impl Display) -> String {
    format!("{inbox}&request={request}")
}

pub(crate) async fn space_request_destination(
    transaction: &DatabaseTransaction,
    web_base: &str,
    tenant_id: &str,
    space_id: Uuid,
    number: i64,
) -> Result<String, PersonRequestError> {
    let key = format_key(KeyKind::Request, number);
    space_record_destination(
        transaction,
        web_base,
        tenant_id,
        space_id,
        ("requests", &key),
    )
    .await
}

pub(crate) async fn space_goal_destination(
    transaction: &DatabaseTransaction,
    web_base: &str,
    tenant_id: &str,
    space_id: Uuid,
    number: i64,
) -> Result<String, PersonRequestError> {
    let key = format_key(KeyKind::Goal, number);
    space_record_destination(transaction, web_base, tenant_id, space_id, ("goals", &key)).await
}

pub(crate) async fn space_task_destination(
    transaction: &DatabaseTransaction,
    web_base: &str,
    tenant_id: &str,
    space_id: Uuid,
    number: i64,
) -> Result<String, PersonRequestError> {
    let key = format_key(KeyKind::Task, number);
    space_record_destination(transaction, web_base, tenant_id, space_id, ("tasks", &key)).await
}

pub(super) async fn space_record_destination(
    transaction: &DatabaseTransaction,
    web_base: &str,
    tenant_id: &str,
    space_id: Uuid,
    (segment, record_key): (&str, &str),
) -> Result<String, PersonRequestError> {
    let key = tenant_id.to_owned();
    let namespace = super::tenants_by_id(transaction, from_ref(&key))
        .await
        .map_err(anyhow::Error::from)?
        .remove(tenant_id)
        .ok_or(PersonRequestError::NotFound)?;
    let space = SpaceSlugRepository::builder()
        .connection(transaction)
        .build()
        .current(&space_id.to_string())
        .await?
        .filter(|space| space.tenant_id.to_string() == tenant_id)
        .ok_or(PersonRequestError::NotFound)?;
    Ok(format!(
        "{}/{segment}/{record_key}",
        space_address(web_base, &namespace.slug, &space.slug)
    ))
}

pub(super) fn is_step_up_page_only(
    settings: &LibrarySettings,
    row: &space_person_request::Model,
) -> bool {
    row.operation
        .as_deref()
        .and_then(|name| settings.control_operations.get(name))
        .is_some_and(|control| control.step_up_page_only())
}

fn step_up_approval_link(
    settings: &LibrarySettings,
    row: &space_person_request::Model,
) -> Option<String> {
    (settings.decision_pages.step_up && super::step_ups::approval_requires_step_up(settings, row))
        .then(|| request_short_link(settings, &row.link_token))
        .flatten()
}

/// The page where this request's person approves it; none where this server shows no such page.
pub(super) async fn approval_page(
    (transaction, state): (&DatabaseTransaction, &LibraryState),
    tenant_id: &str,
    row: &space_person_request::Model,
) -> Result<Option<String>, PersonRequestError> {
    let settings = state.settings();
    let pages = settings.decision_pages;
    if is_step_up_page_only(settings, row) {
        return Ok(pages
            .step_up
            .then(|| request_short_link(settings, &row.link_token))
            .flatten());
    }
    if let Some(link) = step_up_approval_link(settings, row) {
        return Ok(Some(link));
    }
    let base = &settings.web_base;
    if let Some((space_id, number)) = row.space_id.zip(row.number)
        && pages.space
    {
        return space_request_destination(transaction, base, tenant_id, space_id, number)
            .await
            .map(Some);
    }
    if !pages.inbox {
        return Ok(None);
    }
    let inbox = inbox_destination(base, tenant_id);
    Ok(Some(inbox_with_request(&inbox, row.id)))
}

/// Said of a waiting Approval where this server shows no page to approve it on.
pub(super) fn unapprovable(row: &space_person_request::Model) -> Message {
    message!(
        messages,
        "request-approval-unapprovable",
        request = named_request(row, "this")
    )
}

/// Where the person who reads this clicks, since no other call of theirs approves.
pub(super) fn browser_click_words(row: &space_person_request::Model, link: &str) -> Message {
    message!(
        messages,
        "core-caller-browser-only-request-click",
        request = named_request(row, "this"),
        link = MessageValue::Text(link.to_owned())
    )
}

/// A person's CLI sign-in is told commands and links, never agent tools.
pub(super) fn person_in_cli(caller: &Caller) -> bool {
    !caller.is_agent() && caller.channel == Some(ActorChannel::Cli)
}

/// Where a waiting Approval is clicked, for an agent or a person in the CLI who reads it.
pub async fn approval_words(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
) -> Result<Option<String>, PersonRequestError> {
    read_approval_words(state, caller, request, Answering::Read).await
}

/// The Approval's sentence for a resent ask: with no link where the Inbox holds the request.
pub async fn resent_approval_words(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
) -> Result<Option<String>, PersonRequestError> {
    read_approval_words(state, caller, request, Answering::Ask).await
}

/// Said of a Question that still waits: who it asks and whose words answer it.
pub async fn question_words(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
) -> Result<Option<String>, PersonRequestError> {
    let details = &request.details;
    let waits = details.kind == "question" && details.status == PersonRequestStatus::Pending;
    let Some(asked) = details.waits_on.as_ref().filter(|_| waits) else {
        return Ok(None);
    };
    let target = CallTarget::Object(TargetKind::Request, &details.id);
    state
        .run_read(caller, "get_request", target, async |handle| {
            // A team bot's answer names no one.
            let audience = state
                .request_audience(handle.transaction(), caller)
                .await
                .map_err(audience_refusal)?;
            let name = &asked.name;
            Ok((audience != RequestAudience::SharedChannel)
                .then(|| format!("This Question asks {name}; only {name}'s own words answer it.")))
        })
        .await
}

#[derive(Clone, Copy)]
enum Answering {
    Ask,
    Read,
}

async fn read_approval_words(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
    answering: Answering,
) -> Result<Option<String>, PersonRequestError> {
    let id = request.details.id.as_str();
    let told = caller.is_agent() || person_in_cli(caller);
    if !told || request.details.kind != "approval" {
        return Ok(None);
    }
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Object(TargetKind::Request, id),
            async |handle| {
                // A team bot's answer carries no key, person or link.
                let audience = state
                    .request_audience(handle.transaction(), caller)
                    .await
                    .map_err(audience_refusal)?;
                if audience == RequestAudience::SharedChannel {
                    return Ok(None);
                }
                let row = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .read_in_tenant(&caller.tenant_id, id)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                // A due held Not me reads as waiting before its job runs.
                let now = live_database_now(handle.transaction()).await?;
                let row = effective_requests(handle.transaction(), from_ref(&row), now)
                    .await?
                    .pop()
                    .ok_or(PersonRequestError::NotFound)?;
                let at = (handle.transaction(), state);
                waiting_approval_words(at, caller, &row, answering).await
            },
        )
        .await
}

/// The waiting answer to an agent's ask for a control operation, as its Approval reads now.
pub async fn control_wait(
    state: &LibraryState,
    caller: &Caller,
    request: &PersonRequest,
) -> Result<StepUpWait, PersonRequestError> {
    let id = request.details.id.as_str();
    state
        .run_read(
            caller,
            "get_request",
            CallTarget::Object(TargetKind::Request, id),
            async |handle| {
                let row = PersonRequestRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .read_in_tenant(&caller.tenant_id, id)
                    .await?
                    .ok_or(PersonRequestError::NotFound)?;
                let audience = state
                    .request_audience(handle.transaction(), caller)
                    .await
                    .map_err(audience_refusal)?;
                let at = (handle.transaction(), state);
                let detail = if audience == RequestAudience::SharedChannel {
                    unnamed_control_words(&row)
                } else {
                    waiting_approval_words(at, caller, &row, Answering::Ask)
                        .await?
                        .ok_or(PersonRequestError::NotFound)?
                };
                // A control operation's approver is always the person its agent asked for.
                let person = approver_name(handle.transaction(), caller, row.requested_by).await?;
                Ok(StepUpWait::builder()
                    .waiting_on(person)
                    .request_id(Some(id.to_owned()))
                    .short_link(request_short_link(state.settings(), &row.link_token))
                    .detail(agent_only(detail))
                    .destination(approval_page(at, &caller.tenant_id, &row).await?)
                    .build())
            },
        )
        .await
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredApprovalFileBody {
    id: Uuid,
    version_id: Uuid,
}

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct StoredApprovalDetails {
    file: StoredApprovalFileBody,
}

pub(super) fn stored_approval_file(row: &space_person_request::Model) -> Option<(Uuid, Uuid)> {
    if row.operation.is_some() {
        return None;
    }
    let stored: StoredApprovalDetails = serde_json::from_value(row.details.clone()?).ok()?;
    Some((stored.file.id, stored.file.version_id))
}

async fn resolve_approval_file(
    write: &Write<'_>,
    caller: &Caller,
    space_id: Uuid,
    file: Option<&AskApprovalFile>,
) -> Result<Option<StoredApprovalDetails>, PersonRequestError> {
    let Some(file) = file else {
        return Ok(None);
    };
    let tx = write.transaction();
    let tenant = require_stored_id(&caller.tenant_id)?;
    let (file_id, version_id) = lookup_approval_file_ids(tx, (tenant, space_id), file).await?;
    let version_ids = [version_id];
    let fut: Pin<Box<dyn Future<Output = _> + Send>> = Box::pin(readable_versions(
        (tx, write.state()),
        caller,
        "get_request",
        (tenant, &version_ids),
    ));
    let readable = fut
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    if !readable
        .iter()
        .any(|(row, _)| row.id == version_id && row.file_id == file_id)
    {
        return Err(PersonRequestError::NotFound);
    }
    let space_key = space_id.to_string();
    let file_key = file_id.to_string();
    let allowed_fut: Pin<Box<dyn Future<Output = _> + Send>> = Box::pin(allowed_space_files(
        write.state(),
        tx,
        caller,
        [(space_key.as_str(), file_key.as_str())],
    ));
    let (allowed_spaces, allowed_files) = allowed_fut
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    if !allowed_spaces.contains(&space_key) || !allowed_files.contains(&file_key) {
        return Err(PersonRequestError::NotFound);
    }
    Ok(Some(
        StoredApprovalDetails::builder()
            .file(
                StoredApprovalFileBody::builder()
                    .id(file_id)
                    .version_id(version_id)
                    .build(),
            )
            .build(),
    ))
}

async fn lookup_approval_file_ids(
    tx: &DatabaseTransaction,
    (tenant, space_id): (Uuid, Uuid),
    file: &AskApprovalFile,
) -> Result<(Uuid, Uuid), PersonRequestError> {
    let file_id = stored_id(&file.id).ok_or(PersonRequestError::NotFound)?;
    let found = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .in_tenant(tenant, &[file_id])
        .await?
        .into_iter()
        .find(|row| {
            row.id == file_id
                && row.space_id == space_id
                && row.link_address.is_none()
                && row.file_name.is_some()
        })
        .ok_or(PersonRequestError::NotFound)?;
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let version_id = match file.version_id.as_deref() {
        Some(raw) => {
            let id = stored_id(raw).ok_or(PersonRequestError::NotFound)?;
            versions
                .in_tenant_by_id((tenant, id), None)
                .await?
                .filter(|row| row.file_id == found.id && row.space_id == space_id)
                .map(|row| row.id)
                .ok_or(PersonRequestError::NotFound)?
        }
        None => versions
            .latest_live_for_files(from_ref(&found))
            .await?
            .get(&found.id)
            .map(|row| row.id)
            .ok_or(PersonRequestError::NotFound)?,
    };
    Ok((found.id, version_id))
}

pub(super) fn invalid(field: &'static str, detail: Message) -> PersonRequestError {
    PersonRequestError::Validation { field, detail }
}

pub(super) fn clean_text(
    cleaner: &mut TextSanitizer,
    text: &mut String,
    location: &str,
    field: &'static str,
    limit: usize,
) -> Result<(), PersonRequestError> {
    cleaner.clean(text, location);
    if text.trim().is_empty() || text.contains('\0') {
        return Err(invalid(field, blank_field(field)));
    }
    let actual = text.chars().count();
    if actual > limit {
        return Err(PersonRequestError::TooManyCharacters {
            field,
            actual,
            limit,
        });
    }
    Ok(())
}

fn unknown_recipient() -> Message {
    message!(messages, "core-validation-failed-recipient-namespace")
}

fn blank_field(field: &str) -> Message {
    message!(
        messages,
        "core-validation-failed-blank-field",
        field = MessageValue::Text(field.to_owned())
    )
}

pub(super) fn clean_optional(
    cleaner: &mut TextSanitizer,
    text: &mut Option<String>,
    location: &str,
    field: &'static str,
    limit: usize,
) -> Result<(), PersonRequestError> {
    if let Some(text) = text {
        clean_text(cleaner, text, location, field, limit)?;
    }
    Ok(())
}

pub(super) async fn waiting_words(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    class: RequestWordClass,
) -> Result<Option<(String, String)>, PersonRequestError> {
    let (Some(space_id), Some(number)) = (row.space_id, row.number) else {
        return Ok(None);
    };
    let Some(to) = row
        .waits_on
        .filter(|to| caller.is_agent() && Some(*to) != stored_id(caller.person_id()))
    else {
        return Ok(None);
    };
    let person = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .by_ids(&caller.tenant_id, &[to.to_string()])
        .await?
        .into_iter()
        .next()
        .ok_or(PersonRequestError::NotFound)?;
    let destination = waiting_destination(write, caller, row, (space_id, number)).await?;
    let has_chat = write
        .state()
        .connected_agent_in_space(
            write.transaction(),
            &caller.tenant_id,
            &to.to_string(),
            &space_id.to_string(),
        )
        .await?;
    let input = ServerWordsInput::builder()
        .person(person.name)
        .key(format_key(KeyKind::Request, number))
        .request_id(row.id.to_string())
        .destination(destination.clone())
        .request_class(class)
        .has_chat(has_chat)
        .inbox_released(shows_inbox(write.state()))
        .request_kind(row.kind.clone())
        .build();
    let say = write
        .state()
        .settings()
        .server_words
        .render(ServerWordPlace::RequestWaiting, &input);
    Ok((!say.is_empty()).then_some((say, destination)))
}

fn shows_inbox(state: &LibraryState) -> bool {
    let settings = state.settings();
    settings.decision_pages.inbox && settings.released.contains(crate::INBOX_SURFACE)
}

async fn waiting_destination(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
    (space_id, number): (Uuid, i64),
) -> Result<String, PersonRequestError> {
    let at = (write.transaction(), write.state());
    // One Approval never gives two links: this is the one its click sentence gives.
    if row.kind == "approval"
        && let Some(page) = approval_page(at, &caller.tenant_id, row).await?
    {
        return Ok(page);
    }
    space_request_destination(
        write.transaction(),
        &write.state().settings().web_base,
        &caller.tenant_id,
        space_id,
        number,
    )
    .await
}

/// A team bot or an unattended run gets no sentence or address to repeat where others read them.
pub(super) async fn answers_shared_channel(
    write: &Write<'_>,
    caller: &Caller,
) -> Result<bool, PersonRequestError> {
    let audience = write
        .state()
        .request_audience(write.transaction(), caller)
        .await
        .map_err(audience_refusal)?;
    Ok(audience == RequestAudience::SharedChannel)
}

/// An ask's sentence and, when it waits for another person, the request's web address.
async fn ask_words(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<(Option<String>, Option<String>), PersonRequestError> {
    if answers_shared_channel(write, caller).await? {
        return Ok((None, None));
    }
    let (waiting, address) = waiting_words(write, caller, row, RequestWordClass::Urgent)
        .await?
        .unzip();
    let at = (write.transaction(), write.state());
    let approval = waiting_approval_words(at, caller, row, Answering::Ask).await?;
    let say = match (waiting, approval) {
        (Some(waiting), Some(approval)) => Some(format!("{waiting} {approval}")),
        (waiting, approval) => waiting.or(approval),
    };
    Ok((say, address))
}

async fn waiting_approval_words(
    (transaction, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    row: &space_person_request::Model,
    answering: Answering,
) -> Result<Option<String>, PersonRequestError> {
    if let Some(control) = control_operations::of(state.settings(), row)?
        && is_asking_agent(caller, row)
    {
        return control_words((transaction, state), caller, row, control.as_ref()).await;
    }
    let told = caller.is_agent() || person_in_cli(caller);
    let waiting = told && row.kind == "approval" && row.status == "pending";
    let Some(to) = row.waits_on.filter(|_| waiting) else {
        return Ok(None);
    };
    let Some(link) = approval_page((transaction, state), &caller.tenant_id, row).await? else {
        return Ok(Some(unapprovable(row).english()));
    };
    let person = approver_name(transaction, caller, to).await?;
    let mine = Some(to) == stored_id(caller.person_id());
    if !caller.is_agent() {
        return Ok(Some(if mine {
            browser_click_words(row, &link).english()
        } else {
            format!("Only {person}'s click on Approve at {link} counts.")
        }));
    }
    let key = row
        .number
        .map(|number| format_key(KeyKind::Request, number));
    // An ask that has just named their Inbox gives no second place to look.
    let in_inbox =
        matches!(answering, Answering::Ask) && row.number.is_some() && shows_inbox(state);
    let at_link = if in_inbox {
        String::new()
    } else {
        format!(" at {link}")
    };
    Ok(Some(match (mine, key) {
        (true, Some(key)) => format!(
            "{key} waits for {person}. Give {person} this link and ask for a click on Approve: {link}. A yes in chat doesn't approve it. Don't do it until Lorebay says {key} was approved."
        ),
        (true, None) => format!(
            "This request waits for {person}. Give {person} this link and ask for a click on Approve: {link}. A yes in chat doesn't approve it."
        ),
        (false, Some(key)) => format!(
            "Only {person}'s click on Approve{at_link} counts. Don't do it until Lorebay says {key} was approved."
        ),
        (false, None) => format!("Only {person}'s click on Approve{at_link} counts."),
    }))
}

/// What the asking agent reads about its control Approval, which it never acts on itself.
async fn control_words(
    (transaction, state): (&DatabaseTransaction, &LibraryState),
    caller: &Caller,
    row: &space_person_request::Model,
    control: &dyn ControlOperation,
) -> Result<Option<String>, PersonRequestError> {
    let Some(agent) = caller.agent.as_ref() else {
        return Ok(None);
    };
    let key = row
        .number
        .map(|number| format_key(KeyKind::Request, number));
    let Some(to) = row.waits_on.filter(|_| row.status == "pending") else {
        let ended = match (row.status.as_str(), row.resolution_decision.as_deref()) {
            ("resolved", Some("approve_request")) => "approved",
            ("resolved", _) => "declined",
            _ => "withdrawn",
        };
        let name = key.unwrap_or_else(|| "This request".into());
        return Ok(Some(format!("{name} no longer waits: it was {ended}.")));
    };
    let Some(page) = approval_page((transaction, state), &caller.tenant_id, row).await? else {
        return Ok(Some(unapprovable(row).english()));
    };
    let link = request_short_link(state.settings(), &row.link_token).unwrap_or(page);
    let person = approver_name(transaction, caller, to).await?;
    let place = match row.space_id {
        Some(space_id) => {
            SpaceRepository::builder()
                .connection(transaction)
                .build()
                .identities(&caller.tenant_id, &[space_id], &state.settings().catalogs)
                .await?
                .remove(&space_id)
                .ok_or(PersonRequestError::NotFound)?
                .name
        }
        None => {
            super::tenants_by_id(transaction, from_ref(&caller.tenant_id))
                .await
                .map_err(anyhow::Error::from)?
                .remove(&caller.tenant_id)
                .ok_or(PersonRequestError::NotFound)?
                .name
        }
    };
    let target = control
        .target(transaction, Some(caller), &ControlRequest::from(row))
        .await?;
    let arguments = row.arguments.clone().unwrap_or_default();
    let prefix = key.map_or_else(String::new, |key| format!("Raised {key}: "));
    Ok(Some(format!(
        "{prefix}{} asks {person} to approve {}. Nothing changes until {person} approves it: {link}",
        agent.name,
        control.asks(&place, target.as_ref(), &arguments)
    )))
}

/// A team bot may post these words where others read them: no key, person or link.
fn unnamed_control_words(row: &space_person_request::Model) -> String {
    let words = if row.status == "pending" {
        "This change waits for approval. Nothing changes until it is approved."
    } else {
        "This ask no longer waits."
    };
    words.to_owned()
}

async fn approver_name(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    person: Uuid,
) -> Result<String, PersonRequestError> {
    let id = person.to_string();
    people_names(transaction, &caller.tenant_id, from_ref(&id))
        .await?
        .remove(&id)
        .ok_or_else(|| anyhow::anyhow!("Missing approver name").into())
}

/// Refuses an ask for an Approval that no page of this server could approve.
async fn check_approval_page(
    write: &Write<'_>,
    caller: &Caller,
    row: &space_person_request::Model,
) -> Result<(), PersonRequestError> {
    let settings = write.state().settings();
    let pages = settings.decision_pages;
    let shown = if is_step_up_page_only(settings, row) {
        pages.step_up
    } else {
        step_up_approval_link(settings, row).is_some()
            || pages.inbox
            || (row.space_id.is_some() && pages.space)
    };
    let Some(recipient) = row.waits_on.filter(|_| row.kind == "approval" && !shown) else {
        return Ok(());
    };
    let person = approver_name(write.transaction(), caller, recipient).await?;
    Err(PersonRequestError::NoApprovalPage(message!(
        messages,
        "core-server-feature-unsupported-approval-page",
        person = MessageValue::Text(person)
    )))
}

fn clean_options(
    cleaner: &mut TextSanitizer,
    mut options: Vec<AskQuestionOption>,
    location: &str,
    limits: &TextSettings,
) -> Result<Vec<serde_json::Value>, PersonRequestError> {
    let mut labels = BTreeSet::new();
    let mut recommended = 0;
    for (index, option) in options.iter_mut().enumerate() {
        clean_text(
            cleaner,
            &mut option.label,
            location,
            "options.label",
            limits.title,
        )
        .map_err(|error| match error {
            PersonRequestError::Validation { .. } => {
                PersonRequestError::InvalidOptionLabel { index }
            }
            error => error,
        })?;
        if !labels.insert(option.label.clone()) {
            return Err(invalid(
                "options",
                message!(messages, "core-validation-failed-distinct-options"),
            ));
        }
        recommended += usize::from(option.recommended);
    }
    if recommended > 1 {
        return Err(invalid(
            "options",
            message!(messages, "core-validation-failed-one-recommended"),
        ));
    }
    options.sort_by_key(|option| !option.recommended);
    Ok(options.into_iter().map(|option| serde_json::json!({"id": Uuid::now_v7(), "label": option.label, "recommended": option.recommended})).collect())
}

/// Carries a kind that lifts holds to its space, before the ask opens it.
async fn carry_kind(
    write: &mut Write<'_>,
    caller: &Caller,
    input: &AskHostRequest,
) -> Result<(), PersonRequestError> {
    let held = HeldRequest::of(write.state().settings(), None, None, Some(&input.kind));
    if let Some(space) = input.space.as_deref().filter(|_| held.is_some()) {
        let (space, _) = tenant_space(write.transaction(), caller, space).await?;
        write.carry_request(space.id, held);
    }
    Ok(())
}

enum AskRecipient<'a> {
    Approval(&'a AskApproval),
    GoalSponsor { goal: &'a str, agent: &'a str },
    Named(Option<&'a str>),
    TaskSponsor(Option<(Uuid, Uuid)>),
}

async fn open_ask(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    (to, task): (AskRecipient<'_>, Option<&Secret<String>>),
) -> Result<
    (
        AuthorizedSpace,
        (Uuid, Option<Value>),
        Option<space_goal::Model>,
        Option<space_task::Model>,
    ),
    PersonRequestError,
> {
    let authorized = lock_request_space(write, caller, space, WRITE_ROLES).await?;
    let space_id = authorized.space.id.to_string();
    let named_goal = if let AskRecipient::Approval(input) = &to {
        super::goals::approval_goal(write, &authorized, input).await?
    } else {
        None
    };
    let (named, gate) = match to {
        AskRecipient::Approval(input) => {
            let (recipient, gate) =
                approval_recipient(write, caller, &authorized, (named_goal.as_ref(), input))
                    .await?;
            (Some(recipient), gate)
        }
        AskRecipient::Named(to) => (
            Some(resolve_recipient(write.transaction(), caller, &space_id, to).await?),
            None,
        ),
        _ => (None, None),
    };
    let (goal, task) = if let AskRecipient::GoalSponsor { goal, .. } = to {
        let goal = GoalRepository::builder()
            .connection(write.transaction())
            .build()
            .lock_in_space(authorized.space.id, goal)
            .await?
            .ok_or(PersonRequestError::NotFound)?;
        super::goals::hold_after_close(write, &[goal.id]).await?;
        (Some(goal), None)
    } else {
        lock_ask_task_and_goal(write, caller, &authorized.space, (task, named_goal)).await?
    };
    open_space(
        write,
        authorized.space.id,
        SpaceEntry::Target(authorized.role),
    )
    .await?;
    let recipient = match to {
        AskRecipient::Approval(_) | AskRecipient::Named(_) => {
            named.ok_or(PersonRequestError::NotFound)?
        }
        AskRecipient::TaskSponsor(expected) => {
            let task = task.as_ref().ok_or(TaskAccessError::NotFound)?;
            task_sponsor(write, caller, task, expected).await?
        }
        AskRecipient::GoalSponsor { agent, .. } => {
            goal_sponsor(
                write,
                caller,
                goal.as_ref().ok_or(PersonRequestError::NotFound)?,
                agent,
            )
            .await?
        }
    };
    Ok((authorized, (recipient, gate), goal, task))
}

async fn task_sponsor(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
    expected: Option<(Uuid, Uuid)>,
) -> Result<Uuid, PersonRequestError> {
    if !matches!(task.state.as_str(), "working" | "failed")
        && !unpicked_suggestion_author(write, caller, task).await?
    {
        return Err(TaskAccessError::StateRefused(message!(
            messages,
            "task-sponsor-state-invalid"
        ))
        .into());
    }
    if task.agent_id.is_none()
        || expected
            .is_some_and(|(person, agent)| task.person_id != person || task.agent_id != Some(agent))
    {
        return Err(
            TaskAccessError::StateRefused(message!(messages, "task-sponsor-unavailable")).into(),
        );
    }
    sponsor_recipient(write, caller, task.space_id, task.person_id).await
}

async fn unpicked_suggestion_author(
    write: &Write<'_>,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<bool, PersonRequestError> {
    if task.state != "waiting"
        || !write
            .state()
            .settings()
            .released
            .contains(crate::SUGGESTIONS_SURFACE)
    {
        return Ok(false);
    }
    let rows = crate::repository::MemberSuggestionRepository::builder()
        .connection(write.transaction())
        .build()
        .for_task(task.tenant_id, task.space_id, task.id)
        .await?;
    Ok(rows.iter().any(|row| {
        row.author_person_id.to_string() == caller.person_id
            && row.picked_up_at.is_none()
            && row.withdrawn_at.is_none()
    }))
}

async fn sponsor_recipient(
    write: &Write<'_>,
    caller: &Caller,
    space: Uuid,
    sponsor: Uuid,
) -> Result<Uuid, PersonRequestError> {
    let members = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .active_in_space(&caller.tenant_id, &space.to_string())
        .await?;
    if !members
        .iter()
        .any(|m| m.account_id == sponsor && m.role != "viewer")
    {
        return Err(
            TaskAccessError::StateRefused(message!(messages, "task-sponsor-unavailable")).into(),
        );
    }
    if sponsor.to_string() == caller.person_id() {
        return Err(TaskAccessError::PermissionRequired.into());
    }
    Ok(sponsor)
}

async fn goal_sponsor(
    write: &Write<'_>,
    caller: &Caller,
    goal: &space_goal::Model,
    agent: &str,
) -> Result<Uuid, PersonRequestError> {
    let unavailable = || {
        invalid(
            "agent",
            message!(messages, "core-validation-failed-goal-sponsor-agent"),
        )
    };
    let agent = stored_id(agent).ok_or_else(unavailable)?;
    let member = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_agent(goal.space_id, agent)
        .await?
        .filter(|m| m.state == "active" && m.role != "viewer")
        .ok_or_else(unavailable)?;
    let pursuing = GoalPursuitRepository::builder()
        .connection(write.transaction())
        .build()
        .latest_for(&[goal.id])
        .await?
        .iter()
        .any(|p| p.agent_id == agent && p.ended_at.is_none());
    if !pursuing
        && !TaskRepository::builder()
            .connection(write.transaction())
            .build()
            .open_under_goal(goal.id)
            .await?
            .iter()
            .any(|t| t.holder == Some(agent) && matches!(t.state.as_str(), "working" | "waiting"))
    {
        return Err(unavailable());
    }
    sponsor_recipient(write, caller, goal.space_id, member.account_id).await
}

async fn lock_ask_task_and_goal(
    write: &Write<'_>,
    caller: &Caller,
    space: &space::Model,
    (task, named_goal): (Option<&Secret<String>>, Option<space_goal::Model>),
) -> Result<(Option<space_goal::Model>, Option<space_task::Model>), PersonRequestError> {
    let Some(task) = task else {
        return Ok((named_goal, None));
    };
    let tx = write.transaction();
    let observed = resolve_task(tx, caller, Some(space), task.expose())
        .await?
        .filter(|task| task.space_id == space.id)
        .ok_or(TaskAccessError::NotFound)?;
    if named_goal
        .as_ref()
        .is_some_and(|goal| observed.goal_id.is_some_and(|id| id != goal.id))
    {
        return Err(invalid(
            "task_id",
            message!(messages, "core-validation-failed-gate-task-goal"),
        ));
    }
    // Goal before task matches drop_goal's lock order.
    let goal = if named_goal.is_some() {
        named_goal
    } else if let Some(goal_id) = observed.goal_id {
        GoalRepository::builder()
            .connection(tx)
            .build()
            .lock_by_ids(&[goal_id])
            .await?
            .into_iter()
            .next()
    } else {
        None
    };
    super::goals::hold_after_close(write, &goal.iter().map(|g| g.id).collect::<Vec<_>>()).await?;
    let locked = TaskRepository::builder()
        .connection(tx)
        .build()
        .lock_by_id_with(&observed.id.to_string(), LockType::NoKeyUpdate)
        .await?
        .ok_or(TaskAccessError::NotFound)?;
    if locked.goal_id != observed.goal_id {
        write.mark_stale_plan();
        return Err(PersonRequestError::StalePlan);
    }
    Ok((goal, Some(locked)))
}

async fn opening(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    (to, task): (AskRecipient<'_>, Option<&Secret<String>>),
    (kind, check): (&str, Option<&str>),
) -> Result<
    (
        space_person_request::Model,
        Option<space_task::Model>,
        Option<space_goal::Model>,
        Option<Uuid>,
    ),
    PersonRequestError,
> {
    let under_goal = matches!(&to, AskRecipient::Approval(input) if input.goal.is_some());
    let (authorized, (recipient, gate), goal, mut task) =
        open_ask(write, caller, space, (to, task)).await?;
    let check_id = resolve_ask_check(write.transaction(), goal.as_ref(), check).await?;
    let space_id = authorized.space.id.to_string();
    if let Some(task) = task.as_mut() {
        super::task_leases::renew(write, caller, task).await?;
    }
    let (number, link_token) = next_identifiers(write, &space_id).await?;
    let mut row = new_request(
        caller,
        (Some(authorized.space.id), Some(number), link_token),
        (kind, task.as_ref()),
        recipient,
        stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc),
    )?;
    if let Some(goal) = goal.as_ref().filter(|_| under_goal || check_id.is_some()) {
        row.goal_id = Some(goal.id);
        if under_goal {
            row.gate = gate;
        }
    }
    if !under_goal
        && task.is_none()
        && let Some(goal) = goal.as_ref()
    {
        row.goal_id = Some(goal.id);
        row.target_version = goal.terms_version;
    }
    Ok((row, task, goal, check_id))
}

async fn resolve_ask_check(
    tx: &DatabaseTransaction,
    goal: Option<&space_goal::Model>,
    check: Option<&str>,
) -> Result<Option<Uuid>, PersonRequestError> {
    let Some(reference) = check else {
        return Ok(None);
    };
    let Some(goal) = goal else {
        return Err(invalid(
            "check",
            message!(messages, "core-validation-failed-check-needs-goal"),
        ));
    };
    super::goals::resolve_check_id(tx, goal, reference, "check")
        .await
        .map(Some)
        .map_err(|error| match error {
            super::goals::GoalError::Database(err) => PersonRequestError::Database(err),
            super::goals::GoalError::Validation { detail, .. } => invalid("check", detail),
            super::goals::GoalError::NotFound => PersonRequestError::NotFound,
            other => anyhow::Error::from(other).into(),
        })
}

pub(in crate::domain) fn request_check_id(row: &space_person_request::Model) -> Option<Uuid> {
    matches!(row.kind.as_str(), "question" | "approval")
        .then(|| {
            row.values
                .as_ref()?
                .get("check_id")?
                .as_str()
                .and_then(stored_id)
        })
        .flatten()
}

async fn approval_recipient(
    write: &Write<'_>,
    caller: &Caller,
    space: &AuthorizedSpace,
    (goal, input): (Option<&space_goal::Model>, &AskApproval),
) -> Result<(Uuid, Option<Value>), PersonRequestError> {
    let gate = if let Some(goal) = goal {
        super::goals::approval_gate(write.transaction(), goal, input.gate.as_deref()).await?
    } else {
        None
    };
    let recipient = if let (Some(goal), Some(gate)) = (goal, gate.as_ref()) {
        let decider = super::goals::gate_recipient(write.transaction(), goal, gate).await?;
        if input
            .to
            .as_ref()
            .is_some_and(|to| stored_id(to) != Some(decider))
        {
            return Err(invalid(
                "to",
                message!(messages, "core-validation-failed-gate-decider"),
            ));
        }
        Some(decider.to_string())
    } else {
        input.to.clone()
    };
    let recipient = resolve_recipient(
        write.transaction(),
        caller,
        &space.space.id.to_string(),
        recipient.as_deref(),
    )
    .await?;
    Ok((recipient, gate))
}

const MAX_LISTED_PEOPLE: usize = 10;

async fn resolve_recipient(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    space_id: &str,
    to: Option<&str>,
) -> Result<Uuid, PersonRequestError> {
    let members = MemberRepository::builder()
        .connection(transaction)
        .build()
        .active_in_space(&caller.tenant_id, space_id)
        .await?;
    let eligible: Vec<_> = members
        .iter()
        .filter(|member| member.agent_id.is_none() && member.role != "viewer")
        .map(|member| member.account_id)
        .collect();
    let candidate = match to {
        Some(raw) => stored_id(raw),
        None if caller.is_agent() => stored_id(caller.person_id()),
        None => {
            return Err(invalid(
                "to",
                message!(messages, "core-validation-failed-recipient-required"),
            ));
        }
    };
    if let Some(id) = candidate.filter(|id| eligible.contains(id)) {
        return Ok(id);
    }
    let detail = eligible_people_detail(transaction, &caller.tenant_id, &eligible).await?;
    Err(invalid("to", detail))
}

async fn eligible_people_detail(
    transaction: &DatabaseTransaction,
    tenant_id: &str,
    eligible: &[Uuid],
) -> Result<Message, PersonRequestError> {
    let unlisted = message!(messages, "core-validation-failed-recipient");
    if eligible.is_empty() {
        return Ok(unlisted);
    }
    let ids: Vec<String> = eligible.iter().map(ToString::to_string).collect();
    let names = people_names(transaction, tenant_id, &ids).await?;
    let entries: Vec<(String, String)> = ids
        .into_iter()
        .filter_map(|id| names.get(&id).cloned().map(|name| (name, id)))
        .collect();
    if entries.is_empty() {
        return Ok(unlisted);
    }
    let (people, remaining) = format_listed_people(entries);
    Ok(if let Some(count) = remaining {
        message!(
            messages,
            "core-validation-failed-recipient-more",
            people = people,
            count = MessageValue::Count(count)
        )
    } else {
        message!(
            messages,
            "core-validation-failed-recipient-listed",
            people = people
        )
    })
}

/// Formats up to `MAX_LISTED_PEOPLE` `(name, id)` pairs and returns any overflow count.
pub(super) fn format_listed_people(
    mut entries: Vec<(String, String)>,
) -> (MessageValue, Option<i64>) {
    entries.sort_unstable();
    let total = entries.len();
    let listed: Vec<String> = entries
        .into_iter()
        .take(MAX_LISTED_PEOPLE)
        .map(|(name, id)| format!("{name} ({id})"))
        .collect();
    let remaining = (total > MAX_LISTED_PEOPLE)
        .then(|| i64::try_from(total - MAX_LISTED_PEOPLE).unwrap_or(i64::MAX));
    (MessageValue::Text(listed.join(", ")), remaining)
}

/// Takes the space's next request number and a new request's link token.
pub(super) async fn next_identifiers(
    write: &Write<'_>,
    space_id: &str,
) -> Result<(i64, String), DbErr> {
    let transaction = write.transaction();
    let number = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(space_id, space::Column::NextPersonRequestNumber)
        .await?;
    let link_token = reserve_link_token(
        transaction,
        LinkKind::Request,
        write.state().settings().core.short_link_tries,
    )
    .await?;
    Ok((number, link_token))
}

pub(super) async fn lock_tenant_opening(
    write: &Write<'_>,
    caller: &Caller,
    changes_people: bool,
) -> Result<Caller, PersonRequestError> {
    if changes_people {
        lock_caller_for_people_change(write, caller).await
    } else {
        let locked = lock_caller(write, caller).await?;
        lock_tenant_for_write(write.transaction(), &caller.tenant_id)
            .await
            .map_err(SpaceAccessError::from)?;
        Ok(locked)
    }
}

async fn opening_in_tenant(
    write: &Write<'_>,
    caller: &Caller,
    (to, task): (&str, Option<&Secret<String>>),
    kind: &dyn HostRequestKind,
) -> Result<(space_person_request::Model, Option<space_task::Model>), PersonRequestError> {
    // An unnamed agent's request would pass for its sponsor's own and outlast the agent.
    if caller.is_agent() {
        caller.agent()?;
    }
    let caller = &lock_tenant_opening(write, caller, kind.changes_people()).await?;
    if task.is_some() {
        return Err(invalid(
            "task_id",
            message!(messages, "core-validation-failed-task-outside-space"),
        ));
    }
    let recipient = stored_id(to).ok_or_else(|| invalid("to", unknown_recipient()))?;
    // Both rows are held to the commit, so removing either person waits and then sees this request.
    let people = PersonRepository::builder()
        .connection(write.transaction())
        .build()
        .share_ids(
            &caller.tenant_id,
            &[caller.person_id().to_owned(), recipient.to_string()],
        )
        .await?;
    check_active_person(write.handle(), caller).await?;
    let active = people
        .iter()
        .any(|person| person.id == recipient && person.removed_at.is_none() && !person.left);
    if !active {
        return Err(invalid("to", unknown_recipient()));
    }
    let link_token = reserve_link_token(
        write.transaction(),
        LinkKind::Request,
        write.state().settings().core.short_link_tries,
    )
    .await?;
    let row = new_request(
        caller,
        (None, None, link_token),
        (kind.form().as_str(), None),
        recipient,
        stored_time(write.now_millis()?)?.with_timezone(&chrono::Utc),
    )?;
    Ok((row, None))
}

fn new_request(
    caller: &Caller,
    (space_id, number, link_token): (Option<Uuid>, Option<i64>, String),
    (kind, task): (&str, Option<&space_task::Model>),
    recipient: Uuid,
    now: DateTime<Utc>,
) -> Result<space_person_request::Model, PersonRequestError> {
    Ok(space_person_request::Model {
        text_folded: String::new(),
        id: Uuid::now_v7(),
        tenant_id: require_stored_id(&caller.tenant_id)?,
        space_id,
        number,
        link_token,
        requested_by: require_stored_id(caller.person_id())?,
        requester_agent_id: caller.agent_id(),
        reverses_decision: None,
        from_task_id: task.as_ref().map(|task| task.id),
        open_task_id: None,
        goal_id: None,
        gate: None,
        opened_by: None,
        opened_at: None,
        opening_id: None,
        waits_on: Some(recipient),
        status: "pending".into(),
        kind: kind.into(),
        cause: None,
        reason: None,
        reason_code: None,
        reason_values: None,
        decided_by: None,
        decided_at: None,
        created_at: now.fixed_offset(),
        target_version: task.map_or(1, |task| task.result_revision.max(1)),
        blocking: false,
        words_removed: false,
        words_removed_notice_pending: false,
        prompt: None,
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

async fn persist_ask(
    write: &mut Write<'_>,
    caller: &Caller,
    row: space_person_request::Model,
    operation: WriteOperation,
    cleaner: TextSanitizer,
) -> Result<AskedRequest, PersonRequestError> {
    check_approval_page(write, caller, &row).await?;
    PersonRequestRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_many(vec![row.clone().into_active_model()])
        .await?;
    if let Some(person_id) = row.waits_on {
        write.queue_arrival(
            row.tenant_id,
            super::request_arrivals::NewArrival::request(
                row.space_id,
                person_id,
                row.id,
                row.from_task_id,
                row.created_at,
            ),
        );
    }
    request_event(write, caller, &row, operation, None).await?;
    let ((say, address), inbox) = match row.space_id {
        Some(_) => (ask_words(write, caller, &row).await?, None),
        None => {
            let inbox = inbox_destination(&write.state().settings().web_base, &caller.tenant_id);
            ((None, None), Some(inbox_with_request(&inbox, row.id)))
        }
    };
    let mut request = person_request_result(
        &caller.tenant_id,
        Some(caller),
        (write.handle(), write.state()),
        row.space_id.map(|id| id.to_string()).as_deref(),
        super::key::ItemRef::Id(&row.id.to_string()),
    )
    .await?;
    add_control_target(
        (write.transaction(), write.state()),
        caller,
        &row,
        &mut request,
    )
    .await?;
    if row.from_task_id.is_some() || row.goal_id.is_some() {
        super::goals::refresh_request_goals(write, from_ref(&row)).await?;
    }
    Ok(AskedRequest {
        request,
        say,
        address,
        inbox,
        removed: cleaner.into_removals(),
    })
}

fn asked_operation(
    form: RequestForm,
    words: &HostRequestWords,
) -> Result<WriteOperation, PersonRequestError> {
    match (form, words) {
        (RequestForm::Question, HostRequestWords::Question { .. }) => {
            Ok(WriteOperation::AskQuestion)
        }
        (RequestForm::Approval, HostRequestWords::Approval { .. }) => {
            Ok(WriteOperation::AskApproval)
        }
        _ => Err(invalid(
            "kind",
            message!(messages, "core-validation-failed-kind-form"),
        )),
    }
}

fn check_why_line(why: Option<&str>, field: &'static str) -> Result<(), PersonRequestError> {
    if why.is_some_and(|why| why.contains(['\n', '\r'])) {
        let detail = if field == "note" {
            message!(messages, "core-validation-failed-note-line")
        } else {
            message!(messages, "core-validation-failed-why-line")
        };
        return Err(invalid(field, detail));
    }
    Ok(())
}

async fn write_question(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    input: AskQuestion,
    (operation, recipient): (WriteOperation, Option<AskRecipient<'_>>),
) -> Result<AskedRequest, PersonRequestError> {
    write
        .begin_operation(caller, operation, CallTarget::Space(space))
        .await??;
    let (to, field) = if operation == WriteOperation::AskSponsor {
        (recipient.ok_or(PersonRequestError::NotFound)?, "words")
    } else {
        (AskRecipient::Named(input.to.as_deref()), "question")
    };
    let (mut row, task, goal, check_id) = opening(
        write,
        caller,
        space,
        (to, input.task_id.as_ref()),
        ("question", input.check.as_deref()),
    )
    .await?;
    let cleaner = prepare_question(
        &mut row,
        input,
        field,
        (&write.state().settings().core.texts, check_id),
    )?;
    row.blocking &= task
        .as_ref()
        .is_some_and(|task| is_task_holding_caller(caller, task));
    let mut asked = persist_ask(write, caller, row, operation, cleaner).await?;
    if let Some(goal) = goal.filter(|_| task.is_none()) {
        asked.address = Some(
            space_goal_destination(
                write.transaction(),
                &write.state().settings().web_base,
                &caller.tenant_id,
                goal.space_id,
                goal.number,
            )
            .await?,
        );
    }
    Ok(asked)
}

fn prepare_question(
    row: &mut space_person_request::Model,
    input: AskQuestion,
    question_field: &'static str,
    (limits, check_id): (&TextSettings, Option<Uuid>),
) -> Result<TextSanitizer, PersonRequestError> {
    let mut cleaner = TextSanitizer::new();
    prepare_question_with(
        row,
        input,
        &mut cleaner,
        (question_field, "why"),
        (limits, check_id),
    )?;
    Ok(cleaner)
}

fn prepare_question_with(
    row: &mut space_person_request::Model,
    mut input: AskQuestion,
    cleaner: &mut TextSanitizer,
    (question_field, why_field): (&'static str, &'static str),
    (limits, check_id): (&TextSettings, Option<Uuid>),
) -> Result<(), PersonRequestError> {
    if input.wait && row.from_task_id.is_none() {
        return Err(invalid(
            "wait",
            message!(messages, "core-validation-failed-wait-task"),
        ));
    }
    let label = row.number.map_or_else(
        || "the request".to_owned(),
        |number| format_key(KeyKind::Request, number),
    );
    let location = format!("{label}'s question");
    clean_text(
        cleaner,
        &mut input.question,
        &location,
        question_field,
        limits.note,
    )?;
    if why_field != "note" {
        clean_optional(cleaner, &mut input.why, &location, why_field, limits.title)?;
        check_why_line(input.why.as_deref(), why_field)?;
    }
    clean_optional(
        cleaner,
        &mut input.meanwhile,
        &location,
        "meanwhile",
        limits.title,
    )?;
    if let Some(fallback) = &mut input.if_no_answer {
        clean_text(
            cleaner,
            &mut fallback.text,
            &location,
            "if_no_answer.text",
            limits.title,
        )?;
    }
    let options = clean_options(cleaner, input.options, &location, limits)?;
    row.prompt = Some(input.question);
    row.why = input.why;
    row.meanwhile = input.meanwhile;
    row.if_no_answer_text = input
        .if_no_answer
        .as_ref()
        .map(|fallback| fallback.text.clone());
    row.if_no_answer_at = input
        .if_no_answer
        .map(|fallback| fallback.by.0.fixed_offset());
    row.options = Some(serde_json::Value::Array(options));
    row.blocking = input.wait;
    if let Some(check_id) = check_id {
        row.values = Some(serde_json::json!({ "check_id": check_id }));
    }
    Ok(())
}

fn prepare_approval(
    row: &mut space_person_request::Model,
    mut input: AskApproval,
    limits: &TextSettings,
    check_id: Option<Uuid>,
) -> Result<TextSanitizer, PersonRequestError> {
    let mut cleaner = TextSanitizer::new();
    let label = row.number.map_or_else(
        || "the request".to_owned(),
        |number| format_key(KeyKind::Request, number),
    );
    let location = format!("{label}'s approval");
    clean_text(
        &mut cleaner,
        &mut input.action,
        &location,
        "action",
        limits.title,
    )?;
    clean_optional(
        &mut cleaner,
        &mut input.meanwhile,
        &location,
        "meanwhile",
        limits.title,
    )?;
    for value in &mut input.values {
        clean_text(
            &mut cleaner,
            &mut value.name,
            &location,
            "values.name",
            limits.title,
        )?;
        clean_text(
            &mut cleaner,
            &mut value.value,
            &location,
            "values.value",
            limits.reason,
        )?;
    }
    row.prompt = Some(input.action);
    row.meanwhile = input.meanwhile;
    row.values = Some(match check_id {
        Some(check_id) => serde_json::json!({
            "values": input.values,
            "check_id": check_id,
        }),
        None => serde_json::to_value(input.values).map_err(anyhow::Error::from)?,
    });
    Ok(cleaner)
}

/// Hex digits of a Host request confirmation digest; matches `change_reading.rs`.
const HOST_PREVIEW_DIGITS: usize = 16;

fn field_preview_json(plain: Option<&str>, coded: Option<&StoredText>) -> Value {
    if let Some(coded) = coded {
        return coded.canonical_json();
    }
    plain.map_or(Value::Null, |text| Value::String(text.to_owned()))
}

/// Canonical digest over a Host request's stored wording (codes and values, never rendered sentences).
pub(crate) fn host_request_preview(row: &space_person_request::Model) -> Option<String> {
    let host_kind = row.host_kind.as_deref()?;
    let host_words = HostWordsColumn::from_row(row);
    let mut map = Map::new();
    map.insert("host_kind".into(), Value::String(host_kind.to_owned()));
    map.insert("kind".into(), Value::String(row.kind.clone()));
    map.insert(
        "prompt".into(),
        field_preview_json(row.prompt.as_deref(), host_words.prompt.as_ref()),
    );
    map.insert(
        "why".into(),
        field_preview_json(row.why.as_deref(), host_words.why.as_ref()),
    );
    map.insert(
        "meanwhile".into(),
        field_preview_json(row.meanwhile.as_deref(), host_words.meanwhile.as_ref()),
    );
    map.insert(
        "if_no_answer_text".into(),
        field_preview_json(
            row.if_no_answer_text.as_deref(),
            host_words.if_no_answer_text.as_ref(),
        ),
    );
    map.insert(
        "if_no_answer_at".into(),
        row.if_no_answer_at.map_or(Value::Null, |at| {
            Value::Number(at.timestamp_millis().into())
        }),
    );
    map.insert(
        "options".into(),
        row.options.as_ref().map_or(Value::Null, canonical_json),
    );
    map.insert(
        "values".into(),
        row.values.as_ref().map_or(Value::Null, canonical_json),
    );
    map.insert(
        "host_target".into(),
        row.host_target.as_ref().map_or(Value::Null, canonical_json),
    );
    let serialized = serde_json::to_string(&canonical_json(&Value::Object(map))).ok()?;
    Some(sha256_hex(&serialized)[..HOST_PREVIEW_DIGITS].to_owned())
}

fn prepare_request_text(
    text: RequestText,
    cleaner: &mut TextSanitizer,
    (location, field): (&str, &'static str),
    limit: usize,
    catalogs: &Catalogs,
) -> Result<(Option<String>, Option<StoredText>), PersonRequestError> {
    match text {
        RequestText::Plain(mut plain) => {
            clean_text(cleaner, &mut plain, location, field, limit)?;
            Ok((Some(plain), None))
        }
        RequestText::Coded { code, words } => {
            let stored = StoredText::validate(catalogs, &code, &words, field)?;
            Ok((None, Some(stored)))
        }
    }
}

fn encode_request_text_into(
    object: &mut Map<String, Value>,
    text: (Option<String>, Option<StoredText>),
    (text_key, code_key, values_key): (&str, &str, &str),
) {
    match text {
        (Some(plain), None) => {
            object.insert(text_key.into(), Value::String(plain));
        }
        (None, Some(coded)) => {
            object.insert(code_key.into(), Value::String(coded.code));
            object.insert(values_key.into(), Value::Object(coded.values));
        }
        _ => {}
    }
}

fn encode_host_target(
    target: AskHostTarget,
    cleaner: &mut TextSanitizer,
    limits: &TextSettings,
    catalogs: &Catalogs,
) -> Result<Value, PersonRequestError> {
    let title = prepare_request_text(
        target.title,
        cleaner,
        ("the request", "target.title"),
        limits.title,
        catalogs,
    )?;
    let mut object = Map::new();
    object.insert("kind".into(), Value::String(target.kind));
    object.insert("id".into(), Value::String(target.id));
    encode_request_text_into(&mut object, title, ("title", "title_code", "title_values"));
    Ok(Value::Object(object))
}

fn clean_host_options(
    options: Vec<HostQuestionOption>,
    cleaner: &mut TextSanitizer,
    location: &str,
    limits: &TextSettings,
    catalogs: &Catalogs,
) -> Result<Vec<Value>, PersonRequestError> {
    let mut seen = BTreeSet::new();
    let mut recommended = 0;
    let mut prepared = Vec::with_capacity(options.len());
    for (index, option) in options.into_iter().enumerate() {
        let is_plain = matches!(option.label, RequestText::Plain(_));
        let label = prepare_request_text(
            option.label,
            cleaner,
            (location, "options.label"),
            limits.title,
            catalogs,
        )
        .map_err(|error| match error {
            PersonRequestError::Validation { .. } if is_plain => {
                PersonRequestError::InvalidOptionLabel { index }
            }
            error => error,
        })?;
        let key = TextKey::from_pair(label.0.as_deref(), label.1.as_ref());
        if !seen.insert(key) {
            return Err(invalid(
                "options",
                message!(messages, "core-validation-failed-distinct-options"),
            ));
        }
        recommended += usize::from(option.recommended);
        prepared.push((label, option.recommended));
    }
    if recommended > 1 {
        return Err(invalid(
            "options",
            message!(messages, "core-validation-failed-one-recommended"),
        ));
    }
    prepared.sort_by_key(|(_, is_recommended)| !*is_recommended);
    Ok(prepared
        .into_iter()
        .map(|(label, is_recommended)| {
            let mut object = Map::new();
            object.insert("id".into(), Value::String(Uuid::now_v7().to_string()));
            object.insert("recommended".into(), Value::Bool(is_recommended));
            encode_request_text_into(&mut object, label, ("label", "label_code", "label_values"));
            Value::Object(object)
        })
        .collect())
}

fn prepare_host_words(
    row: &mut space_person_request::Model,
    words: HostRequestWords,
    limits: &TextSettings,
    catalogs: &Catalogs,
) -> Result<TextSanitizer, PersonRequestError> {
    let mut cleaner = TextSanitizer::new();
    let label = row.number.map_or_else(
        || "the request".to_owned(),
        |number| format_key(KeyKind::Request, number),
    );
    let mut host_words = HostWordsColumn::default();
    match words {
        HostRequestWords::Question {
            question,
            options,
            why,
            meanwhile,
            if_no_answer,
        } => {
            let location = format!("{label}'s question");
            prepare_host_question_words(
                (row, &mut host_words),
                (question, options, why, meanwhile, if_no_answer),
                &mut cleaner,
                (&location, limits),
                catalogs,
            )?;
        }
        HostRequestWords::Approval {
            action,
            values,
            meanwhile,
        } => {
            let location = format!("{label}'s approval");
            prepare_host_approval_words(
                (row, &mut host_words),
                (action, values, meanwhile),
                &mut cleaner,
                (&location, limits),
                catalogs,
            )?;
        }
    }
    row.host_words = host_words.to_json();
    Ok(cleaner)
}

type HostQuestionParts = (
    RequestText,
    Vec<HostQuestionOption>,
    Option<RequestText>,
    Option<RequestText>,
    Option<HostIfNoAnswer>,
);

fn prepare_host_question_words(
    (row, host_words): (&mut space_person_request::Model, &mut HostWordsColumn),
    (question, options, why, meanwhile, if_no_answer): HostQuestionParts,
    cleaner: &mut TextSanitizer,
    (location, limits): (&str, &TextSettings),
    catalogs: &Catalogs,
) -> Result<(), PersonRequestError> {
    (row.prompt, host_words.prompt) = prepare_request_text(
        question,
        cleaner,
        (location, "question"),
        limits.note,
        catalogs,
    )?;
    if let Some(why) = why {
        let (plain, coded) =
            prepare_request_text(why, cleaner, (location, "why"), limits.title, catalogs)?;
        check_why_line(plain.as_deref(), "why")?;
        (row.why, host_words.why) = (plain, coded);
    }
    if let Some(meanwhile) = meanwhile {
        (row.meanwhile, host_words.meanwhile) = prepare_request_text(
            meanwhile,
            cleaner,
            (location, "meanwhile"),
            limits.title,
            catalogs,
        )?;
    }
    if let Some(fallback) = if_no_answer {
        (row.if_no_answer_text, host_words.if_no_answer_text) = prepare_request_text(
            fallback.text,
            cleaner,
            (location, "if_no_answer.text"),
            limits.title,
            catalogs,
        )?;
        row.if_no_answer_at = Some(fallback.by.0.fixed_offset());
    }
    let encoded = clean_host_options(options, cleaner, location, limits, catalogs)?;
    row.options = Some(Value::Array(encoded));
    Ok(())
}

fn prepare_host_approval_words(
    (row, host_words): (&mut space_person_request::Model, &mut HostWordsColumn),
    (action, values, meanwhile): (RequestText, Vec<HostApprovalValue>, Option<RequestText>),
    cleaner: &mut TextSanitizer,
    (location, limits): (&str, &TextSettings),
    catalogs: &Catalogs,
) -> Result<(), PersonRequestError> {
    (row.prompt, host_words.prompt) = prepare_request_text(
        action,
        cleaner,
        (location, "action"),
        limits.title,
        catalogs,
    )?;
    if let Some(meanwhile) = meanwhile {
        (row.meanwhile, host_words.meanwhile) = prepare_request_text(
            meanwhile,
            cleaner,
            (location, "meanwhile"),
            limits.title,
            catalogs,
        )?;
    }
    let mut encoded_values = Vec::with_capacity(values.len());
    for item in values {
        let name = prepare_request_text(
            item.name,
            cleaner,
            (location, "values.name"),
            limits.title,
            catalogs,
        )?;
        let value = prepare_request_text(
            item.value,
            cleaner,
            (location, "values.value"),
            limits.reason,
            catalogs,
        )?;
        let mut object = Map::new();
        encode_request_text_into(&mut object, name, ("name", "name_code", "name_values"));
        encode_request_text_into(&mut object, value, ("value", "value_code", "value_values"));
        encoded_values.push(Value::Object(object));
    }
    row.values = Some(Value::Array(encoded_values));
    Ok(())
}

// A held Question settles later without the tenant lock a change to people needs.
fn check_people_change(
    kind: &dyn HostRequestKind,
    space: Option<&str>,
) -> Result<(), PersonRequestError> {
    if kind.changes_people() && (kind.form() != RequestForm::Approval || space.is_some()) {
        return Err(invalid(
            "kind",
            message!(messages, "core-validation-failed-kind-people"),
        ));
    }
    Ok(())
}

fn validate_host_target_kind(kind: &str) -> Result<(), PersonRequestError> {
    const HOST_TARGET_KIND_MAX_CHARACTERS: usize = 64;
    if kind.trim().is_empty() || kind.contains('\0') {
        return Err(invalid("target.kind", blank_field("target.kind")));
    }
    let actual = kind.chars().count();
    if actual > HOST_TARGET_KIND_MAX_CHARACTERS {
        return Err(PersonRequestError::TooManyCharacters {
            field: "target.kind",
            actual,
            limit: HOST_TARGET_KIND_MAX_CHARACTERS,
        });
    }
    Ok(())
}
