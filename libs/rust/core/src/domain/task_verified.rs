use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;

use anyhow::Context;
use lorebay_messages::message;
use lorebay_types::{LINK_CEILING, Reference, Secret, is_id_shaped};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, Set};
use serde::{Deserialize, Serialize};
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_links::LinkAddress;
use super::agent_names::{
    agent_name, agent_names_for_caller, agent_names_for_reader, former_person_name,
};
use super::export_build::load_export_people;
use super::id::{encode_task_id, primary_key};
use super::key::{KeyKind, format_key, parse_key};
use super::people::people_with_former;
use super::short_links::{LinkKind, short_link};
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::task_access::{TaskAction, check_task};
use super::task_endings::clean_task_text;
use super::task_marks::{add_agent_marks, verified_slots};
use super::task_result_sections::{ResultDeliverableTombstone, attach_single_evidence_tombstone};
use super::tasks::{TaskError, TaskTarget, readable_task};
use super::{AgentFileTextError, AgentMark, TaskNote, TaskTextError, reject_nul};
use crate::entity::{
    space_task as task, space_task_result as result, space_task_verified_item as item,
    space_task_verified_outcome as outcome,
};
use crate::operation::OperationAccess;
use crate::operation::object_refs;
use crate::repository::{
    TaskResultRepository, TaskVerifiedItemRepository, TaskVerifiedOutcomeRepository,
};
use crate::search_text::folded_text;
use crate::{
    CallTarget, Caller, EventKind, LibraryState, TargetKind, TextSanitizer, Write, WriteOperation,
    messages,
};

pub const TASK_ITEM_VERIFIED: EventKind = EventKind {
    name: "task.item_verified",
    version: 1,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifiedActorKind {
    Agent,
    Person,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifiedAgentOutcome {
    Fail,
    NotRun,
    Pass,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum VerifiedItemState {
    Checked,
    ClaimedPass,
    Failed,
    NotRun,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VerifiedActor {
    pub kind: VerifiedActorKind,
    pub id: String,
    pub name: String,
    #[builder(default = false)]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
    #[builder(default = None)]
    #[serde(skip)]
    pub mark: Option<Box<AgentMark>>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VerifiedOutcome {
    pub id: String,
    pub pass: bool,
    pub by: VerifiedActor,
    pub evidence: Option<String>,
    pub note: Option<String>,
    pub at: i64,
    pub independent: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VerifiedItem {
    pub id: String,
    pub key: String,
    pub what: String,
    pub outcome: VerifiedAgentOutcome,
    pub evidence: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_file_key: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence_tombstone: Option<ResultDeliverableTombstone>,
    pub state: VerifiedItemState,
    pub state_line: String,
    pub checkpoint: Option<String>,
    pub outcomes: Vec<VerifiedOutcome>,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VerifiedItemInput {
    pub what: String,
    pub outcome: VerifiedAgentOutcome,
    #[builder(default = None)]
    pub evidence: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VerifyTaskInput {
    pub pass: bool,
    #[builder(default = None)]
    pub evidence: Option<String>,
    #[builder(default = None)]
    pub note: Option<TaskNote>,
    #[builder(default = None)]
    pub version: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct VerifyTaskResult {
    pub task_id: Secret<String>,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
    pub version: i64,
    pub verified_count: String,
    pub item: VerifiedItem,
    #[serde(skip)]
    pub item_id: Uuid,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

impl VerifiedAgentOutcome {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fail => "fail",
            Self::NotRun => "not_run",
            Self::Pass => "pass",
        }
    }
}

impl TryFrom<&str> for VerifiedAgentOutcome {
    type Error = DbErr;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "fail" => Ok(Self::Fail),
            "not_run" => Ok(Self::NotRun),
            "pass" => Ok(Self::Pass),
            _ => Err(DbErr::Type(format!(
                "Invalid verified agent outcome: {value}"
            ))),
        }
    }
}

impl VerifiedItemState {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Checked => "checked",
            Self::ClaimedPass => "claimed_pass",
            Self::Failed => "failed",
            Self::NotRun => "not_run",
        }
    }
}

pub(super) type VerifiedMap = HashMap<Uuid, (Vec<VerifiedItem>, Option<String>)>;

/// Records an outcome on one Verified item of a finished task's latest result.
pub async fn verify_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    item_key: &str,
    input: VerifyTaskInput,
) -> Result<VerifyTaskResult, TaskError> {
    let validated = validate_verify_input(caller, input)?;
    write
        .begin_operation(caller, WriteOperation::VerifyTask, target.into())
        .await??;
    let task = check_task(write.access(), caller, target.check(TaskAction::Verify)).await?;
    if let Some(evidence) = &validated.evidence {
        crate::check_bytes(
            evidence.as_str(),
            write.state().settings().core.texts.link_address,
        )
        .map_err(|over| TaskError::Validation {
            field: "evidence",
            code: "too_long",
            detail: AgentFileTextError::TooManyBytes(over).message(),
        })?;
    }
    let mut result = record_verified_outcome(write, caller, &task, item_key, validated).await?;
    let slots = verified_slots([&mut result.item]).collect();
    let (state, tx) = (write.state(), write.transaction());
    add_agent_marks(state, tx, &caller.tenant_id, slots).await?;
    Ok(result)
}

/// Resolves a Verified item reference (key or ID) on a task to its immutable ID before a keyed write.
pub async fn resolve_verified_item_id(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    item_ref: &str,
    version: Option<i64>,
) -> Result<Uuid, TaskError> {
    state
        .run_read(
            caller,
            WriteOperation::VerifyTask,
            target.into(),
            async |handle| {
                let task = check_task(
                    OperationAccess::TaskRead(state, handle),
                    caller,
                    target.check(TaskAction::Verify),
                )
                .await?;
                resolve_item_in_tx(handle.transaction(), &task, item_ref, version).await
            },
        )
        .await
}

async fn resolve_item_in_tx(
    tx: &DatabaseTransaction,
    task: &task::Model,
    item_ref: &str,
    version: Option<i64>,
) -> Result<Uuid, TaskError> {
    if let Reference::Id(id) = Reference::parse(item_ref) {
        let row = TaskVerifiedItemRepository::builder()
            .connection(tx)
            .build()
            .by_id(id)
            .await?
            .ok_or(TaskError::VerifiedItemNotFound)?;
        TaskResultRepository::builder()
            .connection(tx)
            .build()
            .by_id(row.task_result_id)
            .await?
            .filter(|result| result.task_id == task.id)
            .ok_or(TaskError::VerifiedItemNotFound)?;
        return Ok(row.id);
    }
    let number = match Reference::parse(item_ref) {
        Reference::Name(name) if !is_id_shaped(name) => {
            parse_key(KeyKind::VerifiedItem, name).ok_or(TaskError::VerifiedItemNotFound)?
        }
        _ => return Err(TaskError::VerifiedItemNotFound),
    };
    if task.result_version == 0 {
        return Err(TaskError::VerifiedItemNotFound);
    }
    item_id_by_number(tx, task, number, version).await
}

async fn item_id_by_number(
    tx: &DatabaseTransaction,
    task: &task::Model,
    number: i64,
    version: Option<i64>,
) -> Result<Uuid, TaskError> {
    let results = TaskResultRepository::builder().connection(tx).build();
    let items = TaskVerifiedItemRepository::builder().connection(tx).build();
    if let Some(given) = version
        && given != task.result_version
        && let Some(row) = results.by_task_version(task.id, given).await?
        && let Some(found) = items
            .for_results(from_ref(&row.id))
            .await?
            .into_iter()
            .find(|item| item.number == number)
    {
        return Ok(found.id);
    }
    let latest = results
        .by_task_version(task.id, task.result_version)
        .await?
        .ok_or(TaskError::VerifiedItemNotFound)?;
    items
        .for_results(from_ref(&latest.id))
        .await?
        .into_iter()
        .find(|item| item.number == number)
        .map(|item| item.id)
        .ok_or(TaskError::VerifiedItemNotFound)
}

/// Reads back a single Verified item and its result's checked count for idempotent replay.
pub async fn read_verified_item(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    item_id: Uuid,
) -> Result<VerifyTaskResult, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id).await?;
                let tx = handle.transaction();
                let item_row = TaskVerifiedItemRepository::builder()
                    .connection(tx)
                    .build()
                    .by_id(item_id)
                    .await?
                    .ok_or(TaskError::VerifiedItemNotFound)?;
                let result_row = TaskResultRepository::builder()
                    .connection(tx)
                    .build()
                    .by_id(item_row.task_result_id)
                    .await?
                    .filter(|row| row.task_id == task.id)
                    .ok_or(TaskError::VerifiedItemNotFound)?;
                let loaded = load_verified_for_results(
                    tx,
                    (&caller.tenant_id, Some(caller)),
                    task.space_id,
                    from_ref(&result_row),
                    None,
                )
                .await?;
                let (items, count) = loaded
                    .get(&result_row.id)
                    .ok_or_else(|| anyhow::anyhow!("Missing verified items for result"))?;
                let mut item = items
                    .iter()
                    .find(|entry| entry.id == item_id.to_string())
                    .cloned()
                    .ok_or(TaskError::VerifiedItemNotFound)?;
                attach_single_evidence_tombstone(tx, &caller.tenant_id, result_row.id, &mut item)
                    .await?;
                let slots = verified_slots([&mut item]).collect();
                add_agent_marks(state, tx, &caller.tenant_id, slots).await?;
                Ok(VerifyTaskResult::builder()
                    .task_id(Secret::from(encode_task_id(task.random_id)))
                    .key(format_key(KeyKind::Task, task.number))
                    .short_link(short_link(
                        state.settings(),
                        LinkKind::Task,
                        &task.link_token,
                    ))
                    .title(task.title)
                    .version(result_row.version)
                    .verified_count(count.clone().unwrap_or_else(|| "0 of 0 checked".into()))
                    .item(item)
                    .item_id(item_row.id)
                    .build())
            },
        )
        .await
}

pub(super) fn prepare_verified_items(
    key: &str,
    items: Vec<VerifiedItemInput>,
    sanitizer: &mut TextSanitizer,
) -> Result<Vec<VerifiedItemInput>, TaskError> {
    let location = format!("{key}'s verified items");
    let mut prepared = Vec::with_capacity(items.len());
    for item in items {
        let mut what = item.what;
        reject_nul(&what, || TaskTextError::NulByte).map_err(|error| TaskError::Text {
            field: "result.verified",
            error,
        })?;
        sanitizer.clean(&mut what, &location);
        if what.trim().is_empty() {
            return Err(TaskError::Text {
                field: "result.verified",
                error: TaskTextError::Empty,
            });
        }
        let evidence = clean_item_evidence(item.evidence, &location, sanitizer)?;
        prepared.push(VerifiedItemInput {
            what,
            outcome: item.outcome,
            evidence,
        });
    }
    Ok(prepared)
}

pub(super) async fn insert_verified_items(
    transaction: &DatabaseTransaction,
    (tenant_id, result_id): (Uuid, Uuid),
    items: Vec<(VerifiedItemInput, Option<Uuid>)>,
    created_at: DateTimeWithTimeZone,
) -> Result<(), TaskError> {
    let models = items
        .into_iter()
        .enumerate()
        .map(|(index, (item, checkpoint_id))| item::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(tenant_id),
            task_result_id: Set(result_id),
            number: Set((index + 1) as i64),
            text_folded: Set(Some(folded_text([
                Some(item.what.as_str()),
                item.evidence.as_deref(),
            ]))),
            what: Set(item.what),
            agent_outcome: Set(item.outcome.as_str().to_owned()),
            evidence: Set(item.evidence),
            evidence_file_number: Set(None),
            checkpoint_id: Set(checkpoint_id),
            created_at: Set(created_at),
        })
        .collect();
    TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build()
        .insert_many(models)
        .await?;
    Ok(())
}

pub(super) async fn load_verified_for_results<C: ConnectionTrait>(
    connection: &C,
    (tenant_id, reader): (&str, Option<&Caller>),
    space_id: Uuid,
    results: &[result::Model],
    preloaded_agents: Option<&HashMap<Uuid, String>>,
) -> Result<VerifiedMap, TaskError> {
    if results.is_empty() {
        return Ok(HashMap::new());
    }
    let result_ids: Vec<Uuid> = results.iter().map(|row| row.id).collect();
    let item_rows = TaskVerifiedItemRepository::builder()
        .connection(connection)
        .build()
        .for_results(&result_ids)
        .await?;
    let item_ids: Vec<Uuid> = item_rows.iter().map(|row| row.id).collect();
    let outcome_rows = TaskVerifiedOutcomeRepository::builder()
        .connection(connection)
        .build()
        .for_items(&item_ids)
        .await?;
    let owned_agents;
    let agents = match preloaded_agents {
        Some(map) => map,
        None => {
            owned_agents = agent_names_for_reader(connection, &[space_id], reader).await?;
            &owned_agents
        }
    };
    let people =
        load_outcome_people(connection, tenant_id, &outcome_rows, reader.is_none()).await?;
    build_verified_map(results, item_rows, outcome_rows, agents, &people)
}

struct ValidatedVerifyInput {
    pass: bool,
    evidence: Option<LinkAddress>,
    note: Option<TaskNote>,
    version: Option<i64>,
}

fn validate_verify_input(
    caller: &Caller,
    input: VerifyTaskInput,
) -> Result<ValidatedVerifyInput, TaskError> {
    if input.version.is_some_and(|version| version < 1) {
        return Err(TaskError::Validation {
            field: "version",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-positive-version"),
        });
    }
    let evidence = input.evidence.map(parse_link_address).transpose()?;
    if (caller.is_agent() || !input.pass) && evidence.is_none() && input.note.is_none() {
        return Err(TaskError::Validation {
            field: "evidence",
            code: "required",
            detail: message!(messages, "core-validation-failed-evidence-or-note"),
        });
    }
    Ok(ValidatedVerifyInput {
        pass: input.pass,
        evidence,
        note: input.note,
        version: input.version,
    })
}

fn parse_link_address(value: String) -> Result<LinkAddress, TaskError> {
    LinkAddress::try_from(value).map_err(|error| {
        let code = match error {
            AgentFileTextError::Empty => "required",
            AgentFileTextError::TooManyBytes(_) | AgentFileTextError::TooManyCharacters(_) => {
                "too_long"
            }
            _ => "invalid",
        };
        TaskError::Validation {
            field: "evidence",
            code,
            detail: error.message(),
        }
    })
}

fn clean_item_evidence(
    evidence: Option<String>,
    location: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<Option<String>, TaskError> {
    let Some(mut text) = evidence else {
        return Ok(None);
    };
    reject_nul(&text, || TaskTextError::NulByte).map_err(|error| TaskError::Text {
        field: "result.verified",
        error,
    })?;
    sanitizer.clean(&mut text, location);
    if text.trim().is_empty() {
        return Err(TaskError::Text {
            field: "result.verified",
            error: TaskTextError::Empty,
        });
    }
    Ok(Some(text))
}

async fn record_verified_outcome(
    write: &mut Write<'_>,
    caller: &Caller,
    task: &task::Model,
    item_key: &str,
    input: ValidatedVerifyInput,
) -> Result<VerifyTaskResult, TaskError> {
    let mut sanitizer = TextSanitizer::new();
    let key = format_key(KeyKind::Task, task.number);
    let (result_row, item_row, all_items, outcome_rows) =
        load_target_item(write.transaction(), task, &key, item_key, input.version).await?;
    let agents = agent_names_for_caller(write.transaction(), &[task.space_id], caller).await?;
    let people = load_verify_people(write.transaction(), caller, &outcome_rows).await?;
    let (before_state, last_at, next_sequence) =
        prior_item_state(&item_row, &result_row, &outcome_rows, (&agents, &people))?;
    let created_at = stored_time(write.now_millis()?.max(last_at))?;
    let independent =
        !caller.is_agent() || stored_id(caller.person_id()) != Some(result_row.person_id);
    let limit = write.state().settings().core.texts.note;
    let (pass, evidence, note) =
        clean_outcome_inputs(caller, &key, input, &item_row, (&mut sanitizer, limit))?;
    let inserted = insert_outcome(
        write.transaction(),
        caller,
        &item_row,
        next_sequence,
        (pass, independent, evidence, note, created_at),
    )
    .await?;
    let mut all_outcomes = outcome_rows;
    all_outcomes.push(inserted);
    let (mut built_item, count) = find_built_item(
        &result_row,
        all_items,
        all_outcomes,
        (&agents, &people, &item_row.id.to_string()),
    )?;
    attach_single_evidence_tombstone(
        write.transaction(),
        &caller.tenant_id,
        result_row.id,
        &mut built_item,
    )
    .await?;
    record_verified_event(
        write,
        caller,
        (task, &result_row, &key),
        (before_state, &built_item, pass, independent),
    );
    let settings = write.state().settings();
    let link = short_link(settings, LinkKind::Task, &task.link_token);
    Ok(VerifyTaskResult::builder()
        .task_id(Secret::from(encode_task_id(task.random_id)))
        .key(key)
        .short_link(link)
        .title(task.title.clone())
        .version(result_row.version)
        .verified_count(count)
        .item(built_item)
        .item_id(item_row.id)
        .removed(sanitizer.into_removals())
        .build())
}

fn prior_item_state(
    item_row: &item::Model,
    result_row: &result::Model,
    outcome_rows: &[outcome::Model],
    (agents, people): (&HashMap<Uuid, String>, &HashMap<String, (String, bool)>),
) -> Result<(VerifiedItemState, i64, i64), TaskError> {
    let existing_for_item: Vec<&outcome::Model> = outcome_rows
        .iter()
        .filter(|row| row.verified_item_id == item_row.id)
        .collect();
    let before_state =
        item_state_from_models(item_row, result_row, &existing_for_item, agents, people)?;
    let last_at = existing_for_item
        .last()
        .map_or(0, |row| wire_time(row.created_at));
    let next_sequence = existing_for_item.last().map_or(1, |row| row.sequence + 1);
    Ok((before_state, last_at, next_sequence))
}

fn clean_outcome_inputs(
    caller: &Caller,
    key: &str,
    input: ValidatedVerifyInput,
    item_row: &item::Model,
    (sanitizer, limit): (&mut TextSanitizer, usize),
) -> Result<(bool, Option<String>, Option<String>), TaskError> {
    let note = input
        .note
        .map(|value| {
            clean_task_text::<TaskNote>(
                value.into(),
                &format!("{key}'s verification note"),
                "note",
                sanitizer,
                limit,
            )
        })
        .transpose()?
        .map(String::from);
    let evidence = resolve_outcome_evidence(caller, input.pass, input.evidence, &note, item_row);
    Ok((input.pass, evidence, note))
}

fn find_built_item(
    result_row: &result::Model,
    all_items: Vec<item::Model>,
    all_outcomes: Vec<outcome::Model>,
    (agents, people, item_id): (
        &HashMap<Uuid, String>,
        &HashMap<String, (String, bool)>,
        &str,
    ),
) -> Result<(VerifiedItem, String), TaskError> {
    let built = build_verified_map(
        from_ref(result_row),
        all_items,
        all_outcomes,
        agents,
        people,
    )?;
    let (items, count) = built
        .get(&result_row.id)
        .context("Missing verified result map entry")?;
    let item = items
        .iter()
        .find(|entry| entry.id == item_id)
        .cloned()
        .context("Missing updated verified item")?;
    Ok((
        item,
        count.clone().unwrap_or_else(|| "0 of 0 checked".into()),
    ))
}

async fn load_target_item(
    transaction: &DatabaseTransaction,
    task: &task::Model,
    key: &str,
    item_ref: &str,
    version: Option<i64>,
) -> Result<
    (
        result::Model,
        item::Model,
        Vec<item::Model>,
        Vec<outcome::Model>,
    ),
    TaskError,
> {
    if task.result_version == 0 {
        return Err(TaskError::VerifiedItemNotFound);
    }
    if let Some(given) = version
        && given != task.result_version
    {
        return Err(TaskError::ResultChanged {
            key: key.to_owned(),
            latest: task.result_version,
            given,
        });
    }
    let result_row = TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .by_task_version(task.id, task.result_version)
        .await?
        .ok_or(TaskError::VerifiedItemNotFound)?;
    let all_items = TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build()
        .for_results(from_ref(&result_row.id))
        .await?;
    let item_row = match Reference::parse(item_ref) {
        Reference::Id(id) => all_items.iter().find(|row| row.id == id),
        Reference::Name(name) if is_id_shaped(name) => None,
        Reference::Name(name) => {
            let number =
                parse_key(KeyKind::VerifiedItem, name).ok_or(TaskError::VerifiedItemNotFound)?;
            all_items.iter().find(|row| row.number == number)
        }
    }
    .cloned()
    .ok_or(TaskError::VerifiedItemNotFound)?;
    let item_ids: Vec<Uuid> = all_items.iter().map(|row| row.id).collect();
    let outcomes = TaskVerifiedOutcomeRepository::builder()
        .connection(transaction)
        .build()
        .for_items(&item_ids)
        .await?;
    Ok((result_row, item_row, all_items, outcomes))
}

fn resolve_outcome_evidence(
    caller: &Caller,
    pass: bool,
    evidence: Option<LinkAddress>,
    note: &Option<String>,
    item_row: &item::Model,
) -> Option<String> {
    if let Some(link) = evidence {
        return Some(String::from(link));
    }
    if !caller.is_agent() && pass && note.is_none() {
        return item_row
            .evidence
            .as_ref()
            .and_then(|raw| LinkAddress::try_from(raw.clone()).ok())
            .filter(|link| link.as_str().len() <= LINK_CEILING as usize)
            .map(String::from);
    }
    None
}

async fn insert_outcome(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    item_row: &item::Model,
    sequence: i64,
    (pass, independent, evidence, note, created_at): (
        bool,
        bool,
        Option<String>,
        Option<String>,
        DateTimeWithTimeZone,
    ),
) -> Result<outcome::Model, TaskError> {
    let agent_id = caller.agent_id().filter(|_| caller.is_agent());
    Ok(TaskVerifiedOutcomeRepository::builder()
        .connection(transaction)
        .build()
        .insert(outcome::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(item_row.tenant_id),
            verified_item_id: Set(item_row.id),
            sequence: Set(sequence),
            pass: Set(pass),
            independent: Set(independent),
            person_id: Set(require_stored_id(&caller.person_id)?),
            agent_id: Set(agent_id),
            evidence: Set(evidence),
            note: Set(note),
            created_at: Set(created_at),
        })
        .await?)
}

fn record_verified_event(
    write: &mut Write<'_>,
    caller: &Caller,
    (task, result_row, key): (&task::Model, &result::Model, &str),
    (before_state, item, pass, independent): (VerifiedItemState, &VerifiedItem, bool, bool),
) {
    let mut reference = object_refs("task", task.id, Some(task.space_id));
    reference.version = Some(result_row.version);
    if let Some(record) = reference.record.as_mut() {
        record.key = Some(key.to_owned());
    }
    let metadata = BTreeMap::from([
        ("before".into(), json!(before_state.as_str())),
        ("after".into(), json!(item.state.as_str())),
        ("item".into(), json!(item.key)),
        ("pass".into(), json!(pass)),
        ("independent".into(), json!(independent)),
    ]);
    write.record_kind_metadata(
        WriteOperation::VerifyTask,
        TASK_ITEM_VERIFIED,
        &caller.tenant_id,
        (vec![reference], metadata),
    );
}

async fn load_outcome_people<C: ConnectionTrait>(
    connection: &C,
    tenant_id: &str,
    outcomes: &[outcome::Model],
    export: bool,
) -> Result<HashMap<String, (String, bool)>, DbErr> {
    let raw_ids: Vec<Uuid> = outcomes
        .iter()
        .filter(|row| row.agent_id.is_none())
        .map(|row| row.person_id)
        .collect();
    if export {
        return load_export_people(connection, tenant_id, raw_ids).await;
    }
    let mut ids: Vec<String> = raw_ids.into_iter().map(|id| id.to_string()).collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    people_with_former(connection, tenant_id, &ids).await
}

async fn load_verify_people(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    outcomes: &[outcome::Model],
) -> Result<HashMap<String, (String, bool)>, DbErr> {
    let mut ids: Vec<String> = outcomes
        .iter()
        .filter(|row| row.agent_id.is_none())
        .map(|row| row.person_id.to_string())
        .collect();
    if !caller.is_agent() {
        ids.push(caller.person_id.clone());
    }
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    people_with_former(transaction, &caller.tenant_id, &ids).await
}

fn item_state_from_models(
    item_row: &item::Model,
    result_row: &result::Model,
    outcome_rows: &[&outcome::Model],
    agents: &HashMap<Uuid, String>,
    people: &HashMap<String, (String, bool)>,
) -> Result<VerifiedItemState, TaskError> {
    let agent_outcome = VerifiedAgentOutcome::try_from(item_row.agent_outcome.as_str())?;
    let result_agent_name = agent_name(agents, result_row.agent_id)?;
    let outcomes = outcome_rows
        .iter()
        .map(|row| to_verified_outcome(row, agents, people))
        .collect::<Result<Vec<_>, _>>()?;
    Ok(derive_state(agent_outcome, &result_agent_name, &outcomes).0)
}

fn build_verified_map(
    results: &[result::Model],
    item_rows: Vec<item::Model>,
    outcome_rows: Vec<outcome::Model>,
    agents: &HashMap<Uuid, String>,
    people: &HashMap<String, (String, bool)>,
) -> Result<VerifiedMap, TaskError> {
    let mut outcomes_by_item: HashMap<Uuid, Vec<VerifiedOutcome>> = HashMap::new();
    for row in outcome_rows {
        let converted = to_verified_outcome(&row, agents, people)?;
        outcomes_by_item
            .entry(row.verified_item_id)
            .or_default()
            .push(converted);
    }
    let mut items_by_result: HashMap<Uuid, Vec<item::Model>> = HashMap::new();
    for row in item_rows {
        items_by_result
            .entry(row.task_result_id)
            .or_default()
            .push(row);
    }
    let mut map = HashMap::with_capacity(results.len());
    for result_row in results {
        let result_agent_name = agent_name(agents, result_row.agent_id)?;
        let rows = items_by_result.remove(&result_row.id).unwrap_or_default();
        let mut built = Vec::with_capacity(rows.len());
        for row in rows {
            let outcomes = outcomes_by_item.remove(&row.id).unwrap_or_default();
            let agent_outcome = VerifiedAgentOutcome::try_from(row.agent_outcome.as_str())?;
            let (state, state_line) = derive_state(agent_outcome, &result_agent_name, &outcomes);
            built.push(
                VerifiedItem::builder()
                    .id(row.id.to_string())
                    .key(format_key(KeyKind::VerifiedItem, row.number))
                    .what(row.what)
                    .outcome(agent_outcome)
                    .evidence(row.evidence)
                    .evidence_file_key(
                        row.evidence_file_number
                            .map(|number| format_key(KeyKind::File, number)),
                    )
                    .state(state)
                    .state_line(state_line)
                    .checkpoint(row.checkpoint_id.map(|id| id.to_string()))
                    .outcomes(outcomes)
                    .build(),
            );
        }
        let checked = built
            .iter()
            .filter(|entry| entry.state == VerifiedItemState::Checked)
            .count();
        let count = (!built.is_empty()).then(|| format!("{checked} of {} checked", built.len()));
        map.insert(result_row.id, (built, count));
    }
    Ok(map)
}

fn to_verified_outcome(
    row: &outcome::Model,
    agents: &HashMap<Uuid, String>,
    people: &HashMap<String, (String, bool)>,
) -> Result<VerifiedOutcome, DbErr> {
    let by = match row.agent_id {
        Some(agent_id) => VerifiedActor::builder()
            .kind(VerifiedActorKind::Agent)
            .id(agent_id.to_string())
            .name(agent_name(agents, agent_id)?)
            .build(),
        None => {
            let person_id = row.person_id.to_string();
            let (name, former) = people
                .get(&person_id)
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing verification person name".into()))?;
            VerifiedActor::builder()
                .kind(VerifiedActorKind::Person)
                .id(person_id)
                .name(name)
                .former(former)
                .build()
        }
    };
    Ok(VerifiedOutcome::builder()
        .id(row.id.to_string())
        .pass(row.pass)
        .by(by)
        .evidence(row.evidence.clone())
        .note(row.note.clone())
        .at(wire_time(row.created_at))
        .independent(row.independent)
        .build())
}

pub(super) fn derive_state(
    agent_outcome: VerifiedAgentOutcome,
    result_agent_name: &str,
    outcomes: &[VerifiedOutcome],
) -> (VerifiedItemState, String) {
    let latest_indep_pass = outcomes
        .iter()
        .rposition(|entry| entry.independent && entry.pass);
    let latest_fail = outcomes.iter().rposition(|entry| !entry.pass);
    if let Some(fail_idx) = latest_fail
        && latest_indep_pass.is_none_or(|pass_idx| fail_idx > pass_idx)
    {
        let actor = &outcomes[fail_idx].by;
        let by = former_person_name(&actor.name, actor.former);
        return (
            VerifiedItemState::Failed,
            format!("failure reported by {by}"),
        );
    }
    if agent_outcome == VerifiedAgentOutcome::Fail && latest_indep_pass.is_none() {
        return (
            VerifiedItemState::Failed,
            format!("failure reported by {result_agent_name}"),
        );
    }
    if let Some(pass_idx) = latest_indep_pass {
        let actor = &outcomes[pass_idx].by;
        let by = former_person_name(&actor.name, actor.former);
        return (VerifiedItemState::Checked, format!("{by} checked this"));
    }
    if let Some(claimed_idx) = outcomes
        .iter()
        .rposition(|entry| !entry.independent && entry.pass)
    {
        let actor = &outcomes[claimed_idx].by;
        let by = former_person_name(&actor.name, actor.former);
        return (
            VerifiedItemState::ClaimedPass,
            format!("{by} says it passes"),
        );
    }
    if agent_outcome == VerifiedAgentOutcome::Pass {
        return (
            VerifiedItemState::ClaimedPass,
            format!("{result_agent_name} says it passes"),
        );
    }
    (VerifiedItemState::NotRun, "not run".to_owned())
}
