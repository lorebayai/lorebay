use super::request_decide::live_database_now;
use std::collections::HashMap;

use chrono::{DateTime, Utc};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_waiting::SESSION_START_OPERATION;
use super::space_access::check_active_person;
use super::stored::require_stored_id;
use super::tasks::{namespace_task_items, namespace_task_spaces};
use super::{NamespaceTaskSummary, TaskError, TaskReviewState, TaskState, TaskSummary};
use crate::repository::{
    AgentArrivalRepository, NamespaceTaskQuery, TaskRepository, TaskResultRepository, TaskSnapshot,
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
    /// The return and decline arrivals of the listed tasks, for a session start to record as named.
    #[serde(skip)]
    #[builder(default = Vec::new())]
    pub sent_back_arrivals: Vec<Uuid>,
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
        host_kind: None,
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
        state.settings().core.task_timers.claim_lease,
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
            sent_back_arrivals: Vec::new(),
        });
    }
    let records = repository
        .list_namespace(&query, &spaces, None, SESSION_START_TASKS_CANDIDATE_LIMIT)
        .await?;
    let listed: Vec<_> = records
        .iter()
        .map(|row| sent_back.get(&row.id).filter(|_| row.state == "done"))
        .collect();
    let items = namespace_task_items(
        handle,
        (state, caller),
        records,
        (now, db_now, &state.settings().core.task_timers),
    )
    .await?;
    Ok(pack_sent_back(items, &listed, total))
}

/// Labels the sent-back tasks, packs the list and keeps the arrivals of the tasks it lists.
fn pack_sent_back(
    mut items: Vec<NamespaceTaskSummary>,
    listed: &[Option<&SentBack>],
    total: u64,
) -> AgentSessionTasks {
    for (item, sent) in items.iter_mut().zip(listed) {
        item.summary.review = sent.map(|sent| sent.review);
    }
    let mut part = pack_session_start_tasks(items, total);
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

/// The agent's unnamed returns and declines whose task still shows its own result that way.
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
// Shortest task line exceeds 20 bytes, so 200 candidates always fills < 2,000.
const SESSION_START_TASKS_CANDIDATE_LIMIT: u64 = 200;

fn pack_session_start_tasks(items: Vec<NamespaceTaskSummary>, total: u64) -> AgentSessionTasks {
    let mut lines = Vec::new();
    let mut tasks = Vec::new();
    let mut more = total;
    let mut shown_bytes = 0;
    for item in items {
        let Some(remaining) = more.checked_sub(1) else {
            break;
        };
        let line = task_line(&item);
        // The plugin adds the ID to each line, then cuts the list at this limit in UTF-8 bytes.
        let id = item.summary.task_id.expose();
        shown_bytes += line.len() + " (task_id: )".len() + id.len() + "\n".len();
        let closing = more_tasks_line(remaining).map_or(0, |closing| closing.len());
        if shown_bytes + closing >= SESSION_START_TASKS_TEXT_LIMIT {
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
        sent_back_arrivals: Vec::new(),
    }
}

fn task_line(item: &NamespaceTaskSummary) -> String {
    let summary = &item.summary;
    let status = task_status_words(summary);
    let mut line = format!(
        "{} · {} · {} · {status}",
        summary.key, summary.title, item.space.name
    );
    if let Some(checkpoint) = &summary.latest_checkpoint {
        line.push_str(" · ");
        line.push_str(&checkpoint.headline);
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
