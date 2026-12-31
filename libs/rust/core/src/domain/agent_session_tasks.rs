use super::agent_departure::bounded_reason_name;
use super::request_decide::live_database_now;
use std::collections::HashMap;
use std::mem::take;

use chrono::{DateTime, TimeDelta, Utc};
use lorebay_types::Secret;
use sea_orm::prelude::DateTimeWithTimeZone;
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_waiting::SESSION_START_OPERATION;
use super::space_access::check_active_person;
use super::space_layout::ago;
use super::stored::require_stored_id;
use super::tasks::{namespace_task_items, namespace_task_spaces};
use super::{
    NamespaceTaskSummary, SpacePart5, TaskClaim, TaskError, TaskReviewState, TaskState, TaskSummary,
};
use crate::repository::{
    AgentArrivalRepository, NamespaceTaskQuery, TaskRepository, TaskResultRepository,
};
use crate::{CallContext, CallTarget, Caller, LibraryState, OperationHandle};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SessionStartMore {
    pub tasks: u64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentSessionTasks {
    pub text: String,
    pub tasks: Vec<NamespaceTaskSummary>,
    pub more: SessionStartMore,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub other_agent_tasks: Option<OtherAgentTasks>,
    /// The return and decline arrivals of the listed tasks, for a session start to keep or hand out.
    #[serde(skip)]
    #[builder(default = Vec::new())]
    pub sent_back_arrivals: Vec<Uuid>,
}

/// The newest tasks the person's other agents hold open in one space, and how many more there are.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OtherAgentTasks {
    pub items: Vec<OtherAgentTask>,
    pub more: u64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct OtherAgentTask {
    pub task_id: Secret<String>,
    pub key: String,
    pub short_link: Option<String>,
    pub title: String,
    pub agent_id: Option<String>,
    pub agent_name: Option<String>,
    pub state: TaskState,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claim: Option<TaskClaim>,
    pub started_at: i64,
    /// How long ago it started, such as "11 minutes ago".
    pub started: String,
}

/// The list as read: each task with its line, and the space the heading names.
struct UnfittedOtherTasks {
    space_name: String,
    items: Vec<(OtherAgentTask, String)>,
    more: u64,
}

/// Reads the agent's held working and waiting tasks, and those returned or declined that it isn't
/// known to have been told of, across allowed spaces under 2,000 characters.
pub async fn read_agent_session_start_tasks(
    state: &LibraryState,
    caller: &Caller,
) -> Result<AgentSessionTasks, TaskError> {
    state
        .run_read(
            caller,
            SESSION_START_OPERATION,
            CallTarget::None,
            async |handle| {
                let db_now = live_database_now(handle.transaction()).await?;
                read_agent_session_start_tasks_unlocked(state, handle, caller, (db_now, None)).await
            },
        )
        .await
}

pub(super) async fn read_agent_session_start_tasks_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (db_now, others_in): (DateTime<Utc>, Option<Uuid>),
) -> Result<AgentSessionTasks, TaskError> {
    let call = CallContext {
        caller,
        operation: SESSION_START_OPERATION.into(),
        target: CallTarget::None,
        space: None,
        person_add: None,
        new_agent: false,
        host_kind: None,
    };
    state
        .allow_call(handle.transaction(), &call)
        .await?
        .map_err(TaskError::from)?;
    read_agent_session_start_tasks_unlocked(state, handle, caller, (db_now, others_in)).await
}

async fn read_agent_session_start_tasks_unlocked(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (db_now, others_in): (DateTime<Utc>, Option<Uuid>),
) -> Result<AgentSessionTasks, TaskError> {
    check_active_person(handle, caller).await?;
    let agent_id = require_stored_id(caller.agent()?)?;
    let sent_back = read_sent_back(handle, caller, agent_id).await?;
    let sent_back_ids: Vec<_> = sent_back.keys().copied().collect();
    let query = NamespaceTaskQuery::builder()
        .tenant_id(caller.tenant_id.as_str())
        .person_id(caller.person_id())
        .agent_id(Some(agent_id))
        .holder(Some(agent_id))
        .sent_back(sent_back_ids.as_slice())
        .build();
    let spaces =
        namespace_task_spaces(state, handle, caller, SESSION_START_OPERATION, &query).await?;
    let now = state.now_millis()?;
    let snapshot = super::task_snapshot::for_namespace(
        handle.transaction(),
        &query,
        &spaces,
        db_now,
        state.settings().core.tasks.claim_lease,
    )
    .await?;
    let repository = TaskRepository::builder()
        .connection(handle.transaction())
        .snapshot(Some(snapshot))
        .build();
    let total = repository.count_namespace(&query, &spaces).await?;
    let records = repository
        .list_namespace(
            &query,
            &spaces,
            None,
            state.settings().core.agents.start_tasks_considered,
        )
        .await?;
    let listed: Vec<_> = records
        .iter()
        .map(|row| sent_back.get(&row.id).filter(|_| row.state == "done"))
        .collect();
    let items = namespace_task_items(
        handle,
        (state, caller),
        records,
        (now, db_now, &state.settings().core.tasks),
    )
    .await?;
    let others = match others_in {
        Some(space) => read_other_agent_tasks((state, handle), caller, (space, db_now)).await?,
        None => None,
    };
    Ok(pack_sent_back(
        items,
        &listed,
        (total, others),
        state.settings().core.texts.cut_title,
    ))
}

/// Adds what the person's other agents hold in a space to what an agent reads on switching to it.
pub(super) async fn add_other_agent_tasks(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    (part5, space): (&mut SpacePart5, Uuid),
) -> Result<(), TaskError> {
    let db_now = live_database_now(handle.transaction()).await?;
    let others = read_other_agent_tasks((state, handle), caller, (space, db_now)).await?;
    if let Some(others) = others {
        let (others, text, _) = fit_other_agent_tasks(others);
        part5.text = Secret::from(format!("{}\n\n{text}", part5.text.expose()));
        part5.other_agent_tasks = Some(others);
    }
    Ok(())
}

async fn read_other_agent_tasks(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    (space, db_now): (Uuid, DateTime<Utc>),
) -> Result<Option<UnfittedOtherTasks>, TaskError> {
    let agent_id = require_stored_id(caller.agent()?)?;
    let query = NamespaceTaskQuery::builder()
        .tenant_id(caller.tenant_id.as_str())
        .person_id(caller.person_id())
        .agent_id(Some(agent_id))
        .build();
    let spaces =
        namespace_task_spaces(state, handle, caller, SESSION_START_OPERATION, &query).await?;
    if !spaces.contains(&space) {
        return Ok(None);
    }
    let lease = state.settings().core.tasks.claim_lease;
    let snapshot =
        super::task_snapshot::for_namespace(handle.transaction(), &query, &[space], db_now, lease)
            .await?;
    let limit = state.settings().core.other_agent_tasks_named.get();
    let (records, total) = TaskRepository::builder()
        .connection(handle.transaction())
        .snapshot(Some(snapshot))
        .build()
        .held_by_others(&query, (space, agent_id), limit as u64)
        .await?;
    let started: Vec<_> = records.iter().map(|row| row.started_at).collect();
    let now = state.now_millis()?;
    let timers = &state.settings().core.tasks;
    let summaries =
        namespace_task_items(handle, (state, caller), records, (now, db_now, timers)).await?;
    let Some(space_name) = summaries.first().map(|item| item.space.name.clone()) else {
        return Ok(None);
    };
    let items: Vec<_> = summaries
        .into_iter()
        .zip(started)
        .filter_map(|(item, started)| {
            Some(other_agent_task(
                item.summary,
                started?,
                now,
                state.settings().core.texts.cut_title,
            ))
        })
        .collect();
    Ok(Some(UnfittedOtherTasks {
        more: total.saturating_sub(items.len() as u64),
        items,
        space_name,
    }))
}

fn other_agent_task(
    summary: TaskSummary,
    started: DateTimeWithTimeZone,
    now: i64,
    cut_title: usize,
) -> (OtherAgentTask, String) {
    let started_at = started.timestamp_millis();
    let started = ago(TimeDelta::milliseconds(now - started_at));
    let line = format!(
        "{} · {} · {} · {} · started {started}",
        summary.key,
        bounded_reason_name(&summary.title, cut_title),
        summary.holder.as_deref().unwrap_or_default(),
        task_status_words(&summary),
    );
    let task = OtherAgentTask {
        task_id: summary.task_id,
        key: summary.key,
        short_link: summary.short_link,
        title: summary.title,
        agent_id: summary.holder_id,
        agent_name: summary.holder,
        state: summary.state,
        claim: summary.claim,
        started_at,
        started,
    };
    (task, line)
}

/// Words the list, counting what doesn't fit its share of the part with what the limit left out.
/// Also returns the bytes the plugin draws it in.
fn fit_other_agent_tasks(list: UnfittedOtherTasks) -> (OtherAgentTasks, String, usize) {
    let total = list.more + list.items.len() as u64;
    let mut lines = vec![format!(
        "Your person's other agents in {}:",
        list.space_name
    )];
    let mut bytes = lines[0].len();
    let closing_room = format!("\nand {total} more").len();
    let mut items = Vec::new();
    for (item, line) in list.items {
        let with_item = bytes + "\n".len() + plugin_line_bytes(&line, &item.task_id);
        if with_item + closing_room >= OTHER_AGENT_TASKS_TEXT_LIMIT {
            break;
        }
        bytes = with_item;
        lines.push(line);
        items.push(item);
    }
    let more = total - items.len() as u64;
    if more > 0 {
        let closing = format!("and {more} more");
        bytes += "\n".len() + closing.len();
        lines.push(closing);
    }
    (OtherAgentTasks { items, more }, lines.join("\n"), bytes)
}

/// The plugin adds the ID to each line, then cuts the list at its limit in UTF-8 bytes.
fn plugin_line_bytes(line: &str, task_id: &Secret<String>) -> usize {
    line.len() + " (task_id: )".len() + task_id.expose().len()
}

/// Labels the sent-back tasks, packs the list and keeps the arrivals of the tasks it lists.
fn pack_sent_back(
    mut items: Vec<NamespaceTaskSummary>,
    listed: &[Option<&SentBack>],
    (total, others): (u64, Option<UnfittedOtherTasks>),
    cut_title: usize,
) -> AgentSessionTasks {
    for (item, sent) in items.iter_mut().zip(listed) {
        item.summary.review = sent.map(|sent| sent.review);
    }
    // The other agents' list keeps its room, so a full list of the agent's own never hides it.
    let others = others.map(fit_other_agent_tasks);
    let taken = others
        .as_ref()
        .map_or(0, |(_, _, bytes)| bytes + "\n".len());
    let mut part = pack_session_start_tasks(
        items,
        total,
        (SESSION_START_TASKS_TEXT_LIMIT - taken, cut_title),
    );
    if let Some((others, text, _)) = others {
        let own = take(&mut part.text);
        part.text = if own.is_empty() {
            text
        } else {
            format!("{own}\n{text}")
        };
        part.other_agent_tasks = Some(others);
    }
    part.sent_back_arrivals = listed
        .iter()
        .take(part.tasks.len())
        .copied()
        .flatten()
        .flat_map(|sent| sent.arrivals.iter().copied())
        .collect();
    part
}

struct SentBack {
    review: TaskReviewState,
    arrivals: Vec<Uuid>,
}

/// The agent's untold returns and declines whose task still shows its own result that way.
async fn read_sent_back(
    handle: OperationHandle<'_>,
    caller: &Caller,
    agent_id: Uuid,
) -> Result<HashMap<Uuid, SentBack>, TaskError> {
    let rows = AgentArrivalRepository::builder()
        .connection(handle.transaction())
        .build()
        .unnamed_sent_back(require_stored_id(&caller.tenant_id)?, agent_id)
        .await?;
    let task_ids: Vec<_> = rows.iter().filter_map(|row| row.task_id).collect();
    // Read after the arrivals, so a listed row's verdict is never newer than the state shown.
    let results = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .latest_for_tasks(&task_ids)
        .await?;
    let mut sent_back = HashMap::new();
    for row in rows {
        let Some(result) = row.task_id.and_then(|id| results.get(&id)) else {
            continue;
        };
        let review = TaskReviewState::try_from(result.review_state.as_str())?;
        let returned_or_declined = matches!(
            review,
            TaskReviewState::ChangesRequested | TaskReviewState::Declined
        );
        if result.agent_id == agent_id && returned_or_declined {
            sent_back
                .entry(result.task_id)
                .or_insert_with(|| SentBack {
                    review,
                    arrivals: Vec::new(),
                })
                .arrivals
                .push(row.id);
        }
    }
    Ok(sent_back)
}

const SESSION_START_TASKS_TEXT_LIMIT: usize = 2000;
// Half the part at most, so long titles there never push out the agent's own tasks.
const OTHER_AGENT_TASKS_TEXT_LIMIT: usize = SESSION_START_TASKS_TEXT_LIMIT / 2;

fn pack_session_start_tasks(
    items: Vec<NamespaceTaskSummary>,
    total: u64,
    (limit, cut_title): (usize, usize),
) -> AgentSessionTasks {
    let mut lines = Vec::new();
    let mut tasks = Vec::new();
    let mut more = total;
    let mut shown_bytes = 0;
    for item in items {
        let Some(remaining) = more.checked_sub(1) else {
            break;
        };
        let line = task_line(&item, cut_title);
        shown_bytes += plugin_line_bytes(&line, &item.summary.task_id) + "\n".len();
        let closing = more_tasks_line(remaining).map_or(0, |closing| closing.len());
        if shown_bytes + closing >= limit {
            break;
        }
        lines.push(line);
        tasks.push(item);
        more = remaining;
    }
    if let Some(closing) = more_tasks_line(more) {
        lines.push(closing);
    }
    AgentSessionTasks {
        text: lines.join("\n"),
        tasks,
        more: SessionStartMore { tasks: more },
        other_agent_tasks: None,
        sent_back_arrivals: Vec::new(),
    }
}

fn task_line(item: &NamespaceTaskSummary, cut_title: usize) -> String {
    let summary = &item.summary;
    let status = task_status_words(summary);
    let mut line = format!(
        "{} · {} · {} · {status}",
        summary.key,
        bounded_reason_name(&summary.title, cut_title),
        item.space.name
    );
    if let Some(checkpoint) = &summary.latest_checkpoint {
        line.push_str(" · ");
        line.push_str(&bounded_reason_name(&checkpoint.headline, cut_title));
    }
    line.push_str(sent_back_ask(summary));
    line
}

/// What an agent does about work that came back; it ends the line, apart from the checkpoint.
fn sent_back_ask(summary: &TaskSummary) -> &'static str {
    match summary.state {
        TaskState::Done if summary.review == Some(TaskReviewState::Declined) => {
            " — tell your person"
        }
        TaskState::Done => {
            " — tell your person; read with get_task, and claim_task takes the next attempt if they want it"
        }
        _ => "",
    }
}

fn task_status_words(summary: &TaskSummary) -> &'static str {
    match summary.state {
        TaskState::Working if summary.claim.as_ref().is_some_and(|claim| claim.lapsed) => {
            "Working · claim lapsed"
        }
        TaskState::Working => "Working",
        TaskState::Waiting => "Waiting on a person",
        TaskState::Done if summary.review == Some(TaskReviewState::Declined) => "Declined",
        TaskState::Done => "Returned",
        _ => "",
    }
}

fn more_tasks_line(more: u64) -> Option<String> {
    match more {
        0 => None,
        1 => Some("1 more task · ask for your tasks".to_owned()),
        n => Some(format!("{n} more tasks · ask for your tasks")),
    }
}
