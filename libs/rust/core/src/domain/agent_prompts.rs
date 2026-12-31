use std::slice::from_ref;

use chrono::{DateTime, Utc};
use lorebay_messages::{Catalogs, Message, Value, message};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_list::{
    AgentListError, AgentListFactsRequest, AgentListItemFacts, load_facts_in_tx,
};
use super::key::{ItemRef, KeyKind, format_key};
use super::short_links::request_short_link;
use super::stored::{require_stored_id, stored_time};
use crate::entity::{space, space_task};
use crate::repository::{
    CheckpointRepository, MemberRepository, PersonRequestRepository, SpaceSlugRepository,
    TaskRepository, TaskResultOpenNoteRepository, TaskResultRepository,
};
use crate::{
    CallTarget, Caller, CallerError, LibrarySettings, LibraryState, OperationHandle, TenantError,
};
use crate::{StoredReason, messages};

/// One pending request waiting on the agent's sponsor in a readable space.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WaitingProposal {
    pub id: String,
    pub key: String,
    pub kind: String,
    pub short_link: Option<String>,
}

/// Core facts and sponsor-waiting requests loaded for `get_agent`.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentDetailFacts {
    pub agent: AgentListItemFacts,
    pub waiting: Vec<WaitingProposal>,
}

/// Prompt action requested for an agent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PromptKind {
    FollowUp,
    Rename,
    Retry,
    Stop,
}

/// Resolved inputs passed from Auth to Core inside `get_agent_prompt`.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentPromptInput {
    pub agent_id: Uuid,
    pub agent_name: String,
    pub kind: PromptKind,
    pub task: Option<String>,
    pub new_name: Option<String>,
    pub name_taken: bool,
}

/// Failure while validating or building a prompt for `get_agent_prompt`.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AgentPromptError {
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Not found")]
    NotFound,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{}", .detail.english())]
    Validation {
        field: &'static str,
        code: &'static str,
        detail: Message,
    },
}

/// Runs `get_agent` policy check once, resolves the target via `prepare`, and loads detail facts in one snapshot.
pub async fn read_agent_transaction<T, E>(
    state: &LibraryState,
    caller: &Caller,
    prepare: impl AsyncFnOnce(&DatabaseTransaction, bool) -> Result<(T, Uuid, Uuid), E>,
) -> Result<(T, AgentDetailFacts), E>
where
    E: From<AgentListError> + From<CallerError> + From<anyhow::Error>,
{
    state
        .run_read(caller, "get_agent", CallTarget::None, async |handle| {
            load_agent_detail((handle, state), caller, prepare).await
        })
        .await
}

/// Skips `get_agent`'s policy check, which could refuse the answer to an already committed write.
pub async fn read_agent_after_write<T, E>(
    state: &LibraryState,
    caller: &Caller,
    prepare: impl AsyncFnOnce(&DatabaseTransaction, bool) -> Result<(T, Uuid, Uuid), E>,
) -> Result<(T, AgentDetailFacts), E>
where
    E: From<AgentListError> + From<CallerError> + From<anyhow::Error>,
{
    state
        .run_server_read(async |handle| load_agent_detail((handle, state), caller, prepare).await)
        .await
}

/// Runs `get_agent_prompt` policy check once, resolves the agent via `prepare`, and renders the prompt in one snapshot.
pub async fn read_agent_prompt_transaction<E>(
    state: &LibraryState,
    caller: &Caller,
    prepare: impl AsyncFnOnce(&DatabaseTransaction) -> Result<AgentPromptInput, E>,
) -> Result<String, E>
where
    E: From<AgentPromptError> + From<CallerError> + From<anyhow::Error>,
{
    state
        .run_read(
            caller,
            "get_agent_prompt",
            CallTarget::None,
            async |handle| {
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(AgentPromptError::from)?;
                let tx = handle.transaction();
                let input = prepare(tx).await?;
                build_agent_prompt(tx, caller, handle.catalogs(), &input)
                    .await
                    .map_err(E::from)
            },
        )
        .await
}

async fn load_agent_detail<T, E>(
    (handle, state): (OperationHandle<'_>, &LibraryState),
    caller: &Caller,
    prepare: impl AsyncFnOnce(&DatabaseTransaction, bool) -> Result<(T, Uuid, Uuid), E>,
) -> Result<(T, AgentDetailFacts), E>
where
    E: From<AgentListError> + From<CallerError> + From<anyhow::Error>,
{
    let now_ms = state.now_millis().map_err(AgentListError::from)?;
    let claim_lease = state.settings().core.tasks.claim_lease;
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(AgentListError::from)?;
    let tx = handle.transaction();
    let sees_open = state
        .sees_open_spaces(tx, caller)
        .await
        .map_err(AgentListError::from)?;
    let now = stored_time(now_ms)
        .map_err(AgentListError::from)?
        .with_timezone(&Utc);
    let (prepared, agent_id, sponsor_id) = prepare(tx, sees_open).await?;
    let request = AgentListFactsRequest {
        agent_ids: vec![agent_id],
        ..Default::default()
    };
    let db_now = super::live_database_now(tx)
        .await
        .map_err(AgentListError::from)?;
    let list_facts = load_facts_in_tx(
        (handle, state),
        caller,
        request,
        (now, db_now, claim_lease),
        sees_open,
    )
    .await?;
    let agent = list_facts
        .agents
        .get(&agent_id)
        .cloned()
        .unwrap_or_default();
    let waiting = load_agent_waiting_requests(
        tx,
        (&caller.tenant_id, caller.person_id(), caller.token_space()),
        (agent_id, sponsor_id),
        (db_now, state.settings()),
    )
    .await?;
    Ok((prepared, AgentDetailFacts { agent, waiting }))
}

async fn load_agent_waiting_requests(
    tx: &DatabaseTransaction,
    (tenant_id, reader_person_id, token_space): (&str, &str, Option<Uuid>),
    (agent_id, sponsor_id): (Uuid, Uuid),
    (now, settings): (DateTime<Utc>, &LibrarySettings),
) -> Result<Vec<WaitingProposal>, AgentListError> {
    let tenant = require_stored_id(tenant_id)?;
    let reader = require_stored_id(reader_person_id)?;
    let reopened =
        super::goals::reopened_gates(tx, super::goals::GateScope::Agent(tenant, agent_id), now)
            .await?;
    let rows = PersonRequestRepository::builder()
        .connection(tx)
        .token_space(token_space)
        .build()
        .waiting_for_agent((tenant, reader), (agent_id, sponsor_id), now, &reopened)
        .await?;
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            row.number.map(|number| WaitingProposal {
                id: row.id.to_string(),
                key: format_key(KeyKind::Request, number),
                kind: super::person_request_list::request_wire_kind(&row).to_owned(),
                short_link: request_short_link(settings, &row.link_token),
            })
        })
        .collect())
}

async fn build_agent_prompt(
    tx: &DatabaseTransaction,
    caller: &Caller,
    catalogs: &Catalogs,
    input: &AgentPromptInput,
) -> Result<String, AgentPromptError> {
    let tenant = require_stored_id(&caller.tenant_id)?;
    let reader = require_stored_id(caller.person_id())?;
    let token_space = caller.token_space();
    match input.kind {
        PromptKind::Stop => build_stop_prompt(tx, (tenant, reader, token_space), input).await,
        PromptKind::FollowUp => {
            build_follow_up_prompt(tx, (tenant, reader, token_space), input).await
        }
        PromptKind::Retry => {
            build_retry_prompt(tx, (tenant, reader, token_space), catalogs, input).await
        }
        PromptKind::Rename => build_rename_prompt(tx, (tenant, reader, token_space), input).await,
    }
}

async fn build_stop_prompt(
    tx: &DatabaseTransaction,
    (tenant, reader, token_space): (Uuid, Uuid, Option<Uuid>),
    input: &AgentPromptInput,
) -> Result<String, AgentPromptError> {
    let latest = TaskRepository::builder()
        .connection(tx)
        .token_space(token_space)
        .build()
        .latest_live_for_agent(tenant, reader, input.agent_id)
        .await?;
    let first = stop_prompt_line(latest.map(|(task, _)| task.number));
    Ok(format!(
        "{first}\nStopping happens in {}'s own chat.",
        input.agent_name
    ))
}

async fn build_follow_up_prompt(
    tx: &DatabaseTransaction,
    (tenant, reader, token_space): (Uuid, Uuid, Option<Uuid>),
    input: &AgentPromptInput,
) -> Result<String, AgentPromptError> {
    let latest = TaskRepository::builder()
        .connection(tx)
        .token_space(token_space)
        .build()
        .latest_for_follow_up(tenant, reader, input.agent_id)
        .await?;
    let Some((task, space)) = latest else {
        return Ok("Follow up on your recent work in Lorebay.".to_owned());
    };
    let key = format_key(KeyKind::Task, task.number);
    let space_slug = prompt_space_slug(tx, space.id).await?;
    Ok(match task.state.as_str() {
        "working" | "waiting" => {
            format!("Continue {key} in {space_slug} from its latest checkpoint.")
        }
        "done" => {
            format!("Follow up on {key} in {space_slug} from its recorded result and checkpoints.")
        }
        _ => {
            format!(
                "Start a new task in {space_slug} linked to {key} (`follows_up`) to continue from its recorded ending."
            )
        }
    })
}

async fn retry_task(
    repo: &TaskRepository<'_, DatabaseTransaction>,
    (tenant, reader): (Uuid, Uuid),
    raw_task: &str,
) -> Result<(space_task::Model, space::Model), AgentPromptError> {
    match ItemRef::parse(KeyKind::Task, raw_task) {
        ItemRef::Id(id) => repo
            .visible_by_random_id(tenant, reader, id)
            .await?
            .ok_or(AgentPromptError::NotFound),
        ItemRef::Key(number) => {
            let mut rows = repo.visible_by_key_number(tenant, reader, number).await?;
            match rows.len() {
                0 => Err(AgentPromptError::NotFound),
                1 => Ok(rows.remove(0)),
                _ => Err(AgentPromptError::Validation {
                    field: "task",
                    code: "ambiguous",
                    detail: message!(
                        messages,
                        "core-validation-failed-agent-prompt-task-ambiguous"
                    ),
                }),
            }
        }
    }
}

async fn build_retry_prompt(
    tx: &DatabaseTransaction,
    (tenant, reader, token_space): (Uuid, Uuid, Option<Uuid>),
    catalogs: &Catalogs,
    input: &AgentPromptInput,
) -> Result<String, AgentPromptError> {
    let raw_task = input.task.as_deref().unwrap_or_default();
    let repo = TaskRepository::builder()
        .connection(tx)
        .token_space(token_space)
        .build();
    let (task, space) = retry_task(&repo, (tenant, reader), raw_task).await?;
    let owns_task = task.holder == Some(input.agent_id) || task.agent_id == Some(input.agent_id);
    if !owns_task || task.state != "failed" {
        return Err(AgentPromptError::Validation {
            field: "task",
            code: "invalid",
            detail: message!(messages, "core-validation-failed-agent-prompt-task"),
        });
    }
    let checkpoint = CheckpointRepository::builder()
        .connection(tx)
        .build()
        .latest_text_for_task(task.id)
        .await?;
    let (result_next, result_open) =
        load_retry_result_sections(tx, task.id, task.result_version).await?;
    let state_reason = StoredReason::task(&task).map(|reason| reason.message(catalogs).english());
    let (next_step, what_it_needs) = extract_retry_context(
        (task.failure_next.as_deref(), task.failure_needs.as_deref()),
        (
            result_next.as_deref(),
            result_open.as_deref(),
            task.result_changed_at,
        ),
        checkpoint
            .as_ref()
            .map(|(content, created_at)| (content.as_str(), *created_at)),
        state_reason.as_deref(),
    );
    let key = format_key(KeyKind::Task, task.number);
    let space_slug = prompt_space_slug(tx, space.id).await?;
    Ok(format!(
        "Retry {key} in {space_slug}.\nLast next step: {next_step}\nWhat it needs: {what_it_needs}\nStart a new task in {space_slug} linked to {key} and leave {key} Failed."
    ))
}

async fn prompt_space_slug(
    tx: &DatabaseTransaction,
    space_id: Uuid,
) -> Result<String, AgentPromptError> {
    let current = SpaceSlugRepository::builder()
        .connection(tx)
        .build()
        .current(&space_id.to_string())
        .await?
        .ok_or(AgentPromptError::NotFound)?;
    Ok(current.slug)
}

async fn build_rename_prompt(
    tx: &DatabaseTransaction,
    (tenant, sponsor, token_space): (Uuid, Uuid, Option<Uuid>),
    input: &AgentPromptInput,
) -> Result<String, AgentPromptError> {
    let space = MemberRepository::builder()
        .connection(tx)
        .token_space(token_space)
        .build()
        .latest_agent_spaces((tenant, sponsor), input.agent_id, 1)
        .await?
        .into_iter()
        .next();
    let Some(space) = space else {
        return Err(AgentPromptError::Validation {
            field: "agent",
            code: "no_space",
            detail: message!(
                messages,
                "core-validation-failed-agent-prompt-no-space",
                agent = Value::Text(input.agent_name.clone())
            ),
        });
    };
    let new_name = input.new_name.as_deref().unwrap_or_default();
    if input.name_taken {
        return Err(AgentPromptError::Validation {
            field: "name",
            code: "taken",
            detail: message!(
                messages,
                "core-validation-failed-agent-prompt-name-taken",
                name = Value::Text(new_name.to_owned())
            ),
        });
    }
    let args = serde_json::json!({
        "name": new_name,
        "code": space.join_code,
        "rename_of": input.agent_id.to_string(),
    });
    Ok(format!(
        "Rename yourself to {new_name} by calling `join_space` with {args}."
    ))
}

async fn load_retry_result_sections(
    tx: &DatabaseTransaction,
    task_id: Uuid,
    result_version: i64,
) -> Result<(Option<String>, Option<String>), DbErr> {
    let result_repo = TaskResultRepository::builder().connection(tx).build();
    let row = match result_repo.by_task_version(task_id, 0).await? {
        Some(row) => Some(row),
        None if result_version > 0 => result_repo.by_task_version(task_id, result_version).await?,
        None => None,
    };
    let Some(row) = row else {
        return Ok((None, None));
    };
    let notes = TaskResultOpenNoteRepository::builder()
        .connection(tx)
        .build()
        .for_results(from_ref(&row.id))
        .await?;
    let open = (!notes.is_empty()).then(|| {
        notes
            .into_iter()
            .map(|note| note.text)
            .collect::<Vec<_>>()
            .join("; ")
    });
    Ok((row.next, open))
}

fn extract_retry_context(
    failure: (Option<&str>, Option<&str>),
    result: (Option<&str>, Option<&str>, Option<DateTimeWithTimeZone>),
    checkpoint: Option<(&str, DateTimeWithTimeZone)>,
    state_reason: Option<&str>,
) -> (String, String) {
    let next_step = trimmed_nonempty(failure.0)
        .or_else(|| {
            latest_section_choice(
                trimmed_nonempty(result.0),
                result.2,
                checkpoint,
                &["last next step", "next step", "next"],
                Prefer::Checkpoint,
            )
        })
        .or_else(|| trimmed_nonempty(checkpoint.map(|(text, _)| text)))
        .unwrap_or_else(|| "none recorded".to_owned());
    let what_it_needs = trimmed_nonempty(failure.1)
        .or_else(|| {
            latest_section_choice(
                trimmed_nonempty(result.1),
                result.2,
                checkpoint,
                &["what it needs", "needs", "open"],
                Prefer::Result,
            )
        })
        .or_else(|| trimmed_nonempty(state_reason))
        .unwrap_or_else(|| "none recorded".to_owned());
    (next_step, what_it_needs)
}

fn trimmed_nonempty(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
}

#[derive(Clone, Copy, Debug)]
enum Prefer {
    Checkpoint,
    Result,
}

fn latest_section_choice(
    result_step: Option<String>,
    result_at: Option<DateTimeWithTimeZone>,
    checkpoint: Option<(&str, DateTimeWithTimeZone)>,
    labels: &[&str],
    prefer: Prefer,
) -> Option<String> {
    let checkpoint_step = checkpoint.and_then(|(text, _)| extract_labeled_section(text, labels));
    match (result_step, checkpoint_step) {
        (Some(res_step), Some(cp_step)) => {
            let prefer_result = match (result_at, checkpoint.map(|(_, at)| at)) {
                (Some(res_at), Some(cp_at)) => res_at >= cp_at,
                _ => matches!(prefer, Prefer::Result),
            };
            Some(if prefer_result { res_step } else { cp_step })
        }
        (res, cp) => match prefer {
            Prefer::Checkpoint => cp.or(res),
            Prefer::Result => res.or(cp),
        },
    }
}

fn extract_labeled_section(text: &str, labels: &[&str]) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let Some(rest) = match_section_label(line, labels) else {
            continue;
        };
        if !rest.is_empty() {
            return Some(rest);
        }
        let mut collected = Vec::new();
        for next_line in &lines[idx + 1..] {
            let trimmed = next_line.trim();
            if trimmed.is_empty() || is_any_section_label(trimmed) {
                break;
            }
            collected.push(trimmed);
        }
        if !collected.is_empty() {
            return Some(collected.join(" "));
        }
    }
    None
}

fn match_section_label(line: &str, labels: &[&str]) -> Option<String> {
    let (label, rest) = split_label(line)?;
    labels
        .iter()
        .any(|candidate| label.eq_ignore_ascii_case(candidate))
        .then(|| rest.trim().to_owned())
}

fn is_any_section_label(line: &str) -> bool {
    split_label(line).is_some()
}

fn split_label(line: &str) -> Option<(String, &str)> {
    let trimmed = line.trim();
    let unbulleted = trimmed
        .strip_prefix("- ")
        .or_else(|| trimmed.strip_prefix("* "))
        .unwrap_or(trimmed)
        .trim_start();
    if let Some(after_bold) = unbulleted.strip_prefix("**")
        && let Some((label, rest)) = after_bold.split_once("**")
    {
        let clean = label.trim().trim_end_matches(':').trim();
        if !clean.is_empty() {
            let rest = rest.trim_start().strip_prefix(':').unwrap_or(rest).trim();
            return Some((clean.to_owned(), rest));
        }
    }
    let (label, rest) = unbulleted.split_once(':')?;
    let clean = label.trim();
    (!clean.is_empty() && clean.len() <= 32).then(|| (clean.to_owned(), rest.trim()))
}

pub(super) fn stop_prompt_line(task: Option<i64>) -> String {
    match task {
        Some(number) => message!(
            messages,
            "goal-spend-stop-task",
            task = Value::Text(format_key(KeyKind::Task, number))
        )
        .english(),
        None => message!(messages, "goal-spend-stop-current").english(),
    }
}
