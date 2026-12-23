use super::request_decide::live_database_now;
use std::collections::HashMap;
use std::iter::once;

use chrono::{DateTime, Utc};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_waiting::SESSION_START_OPERATION;
use super::space_access::check_active_person;
use super::stored::require_stored_id;
use super::tasks::{namespace_task_items, namespace_task_spaces};
use super::{NamespaceTaskSummary, TaskError, TaskReviewState, TaskState, TaskSummary};
use crate::repository::{AgentArrivalRepository, NamespaceTaskQuery, TaskRepository, TaskSnapshot};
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
}

/// Reads the agent's held working and waiting tasks, and those returned or declined that no
/// session start has named, across allowed spaces under 2,000 characters.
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
                read_agent_session_start_tasks_unlocked(state, handle, caller, db_now).await
            },
        )
        .await
}

pub(super) async fn read_agent_session_start_tasks_in(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    db_now: DateTime<Utc>,
) -> Result<AgentSessionTasks, TaskError> {
    let call = CallContext {
        caller,
        operation: SESSION_START_OPERATION.into(),
        target: CallTarget::None,
        space: None,
        person_add: None,
        new_agent: false,
    };
    state
        .allow_call(handle.transaction(), &call)
        .await?
        .map_err(TaskError::from)?;
    read_agent_session_start_tasks_unlocked(state, handle, caller, db_now).await
}

async fn read_agent_session_start_tasks_unlocked(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    db_now: DateTime<Utc>,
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
    let snapshot = TaskSnapshot::for_namespace(
        handle.transaction(),
        &query,
        &spaces,
        db_now,
        state.settings().task_timers.claim_lease,
    )
    .await?;
    let repository = TaskRepository::builder()
        .connection(handle.transaction())
        .snapshot(Some(snapshot))
        .build();
    let total = repository.count_namespace(&query, &spaces).await?;
    if total == 0 {
        return Ok(AgentSessionTasks {
            text: String::new(),
            tasks: Vec::new(),
            more: SessionStartMore { tasks: 0 },
        });
    }
    let records = repository
        .list_namespace(&query, &spaces, None, SESSION_START_TASKS_CANDIDATE_LIMIT)
        .await?;
    let reviews: Vec<_> = records
        .iter()
        .map(|row| {
            sent_back
                .get(&row.id)
                .copied()
                .filter(|_| row.state == "done")
        })
        .collect();
    let mut items = namespace_task_items(
        handle,
        (state, caller),
        records,
        (now, db_now, &state.settings().task_timers),
    )
    .await?;
    for (item, review) in items.iter_mut().zip(reviews) {
        item.summary.review = review;
    }
    Ok(pack_session_start_tasks(items, total))
}

async fn read_sent_back(
    handle: OperationHandle<'_>,
    caller: &Caller,
    agent_id: Uuid,
) -> Result<HashMap<Uuid, TaskReviewState>, TaskError> {
    let rows = AgentArrivalRepository::builder()
        .connection(handle.transaction())
        .build()
        .unnamed_sent_back(require_stored_id(&caller.tenant_id)?, agent_id)
        .await?;
    // Rows come oldest first, so a changed verdict replaces the one before it.
    Ok(rows
        .into_iter()
        .filter_map(|row| {
            let review = if row.kind == "return" {
                TaskReviewState::ChangesRequested
            } else {
                TaskReviewState::Declined
            };
            Some((row.task_id?, review))
        })
        .collect())
}

const SESSION_START_TASKS_TEXT_LIMIT: usize = 2000;
// Shortest task line exceeds 20 chars, so 200 candidates always fills < 2,000 characters.
const SESSION_START_TASKS_CANDIDATE_LIMIT: u64 = 200;

fn pack_session_start_tasks(items: Vec<NamespaceTaskSummary>, total: u64) -> AgentSessionTasks {
    let mut lines = Vec::new();
    let mut tasks = Vec::new();
    let mut more = total;
    for item in items {
        let Some(remaining) = more.checked_sub(1) else {
            break;
        };
        let line = task_line(&item);
        let closing = more_tasks_line(remaining);
        let candidate = lines
            .iter()
            .chain(once(&line))
            .chain(closing.as_ref())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        if candidate.chars().count() >= SESSION_START_TASKS_TEXT_LIMIT {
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
    }
}

fn task_line(item: &NamespaceTaskSummary) -> String {
    let summary = &item.summary;
    let status = task_status_words(summary);
    match &summary.latest_checkpoint {
        Some(checkpoint) => format!(
            "{} · {} · {} · {status} · {}",
            summary.key, summary.title, item.space.name, checkpoint.headline
        ),
        None => format!(
            "{} · {} · {} · {status}",
            summary.key, summary.title, item.space.name
        ),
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
