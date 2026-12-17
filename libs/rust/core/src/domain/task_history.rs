use lorebay_database::cursor_timestamp;
use lorebay_http::DEFAULT_PAGE_LIMIT;
use lorebay_types::{KeysetPosition, SortKey};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;

use super::agent_names::{agent_name, agent_names};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::tasks::{readable_task, task_in_space};
use super::{Checkpoint, MAX_PAGE_SIZE, PageSizeError, TaskError, TaskTarget};
use crate::domain::stored::valid_wire_time;
use crate::entity::space_task;
use crate::repository::CheckpointRepository;
use crate::{Caller, LibraryState};

/// The most characters a checkpoint preview takes on the surface that returns it.
pub const CHECKPOINT_PREVIEW_MAX_CHARACTERS: usize = 20_000;

/// Returns the characters a surface writes for one checkpoint.
pub type CheckpointSize = fn(&Checkpoint) -> anyhow::Result<usize>;

/// A page argument as the caller sent it, checked once the caller may read the task.
#[derive(Clone, Debug)]
pub enum PageArgument {
    Json(Value),
    Text(String),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(default = None, setter(into)))]
pub struct HistoryPageInput {
    /// 1 to 100; 25 when absent.
    pub limit: Option<PageArgument>,
    pub cursor: Option<PageArgument>,
}

/// A page of a task's checkpoints, oldest first.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskHistory {
    pub items: Vec<Checkpoint>,
    /// The task's total checkpoints, on every page.
    pub count: u64,
    pub next_cursor: Option<String>,
}

/// A task's newest checkpoints, newest first, and how many older ones didn't fit.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentCheckpointPreview {
    pub items: Vec<Checkpoint>,
    pub omitted: u64,
}

impl HistoryPageInput {
    fn limit(&self) -> Result<u64, PageSizeError> {
        let limit = match &self.limit {
            None => Some(u64::from(DEFAULT_PAGE_LIMIT)),
            Some(PageArgument::Json(value)) => value.as_u64(),
            Some(PageArgument::Text(text)) => text.parse().ok(),
        };
        limit
            .filter(|limit| (1..=MAX_PAGE_SIZE).contains(limit))
            .ok_or(PageSizeError)
    }

    fn cursor(&self) -> Result<Option<&str>, TaskError> {
        let cursor = match &self.cursor {
            None => return Ok(None),
            Some(PageArgument::Json(value)) => value.as_str(),
            Some(PageArgument::Text(text)) => Some(text.as_str()),
        };
        cursor.map(Some).ok_or(TaskError::InvalidCursor)
    }
}

/// Reads a page of a task's checkpoints, refusing an unreadable task before a bad page argument.
pub async fn read_task_history(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    page: HistoryPageInput,
) -> Result<TaskHistory, TaskError> {
    state
        .run_read(caller, "get_task_history", target.into(), async |handle| {
            let task = match target.path_space {
                Some(space) => task_in_space(handle, caller, space, target.task_id).await?,
                None => readable_task(handle, caller, target.task_id).await?,
            };
            history_page(handle.transaction(), caller, &task, &page).await
        })
        .await
}

const PREVIEW_CHUNK: u64 = 25;
const PREVIEW_FRAME: &str = r#"{"items":[],"omitted":}"#;

async fn history_page(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    page: &HistoryPageInput,
) -> Result<TaskHistory, TaskError> {
    let limit = page.limit()?;
    let binding = cursor_binding(format!("get_task_history:{}", task.id), 1, caller);
    let after = decode_keyset(&binding, page.cursor()?, TaskError::InvalidCursor)?;
    if after.as_ref().is_some_and(|after| !is_stored_time(after)) {
        return Err(TaskError::InvalidCursor);
    }
    let checkpoints = CheckpointRepository::builder()
        .connection(transaction)
        .build();
    let count = checkpoints.count(task.id).await?;
    let rows = checkpoints.oldest(task.id, after.as_ref(), limit).await?;
    let names = agent_names(transaction, &[task.space_id]).await?;
    let items = rows
        .items
        .into_iter()
        .map(|row| {
            let name = agent_name(&names, row.agent_id)?;
            Checkpoint::try_from((row, name))
        })
        .collect::<Result<Vec<_>, DbErr>>()?;
    let next_cursor = rows
        .next
        .map(|next| encode_keyset(&binding, next.sort_key, next.id));
    Ok(TaskHistory {
        items,
        count,
        next_cursor,
    })
}

fn is_stored_time(position: &KeysetPosition) -> bool {
    let SortKey::Time(time) = position.sort_key else {
        return false;
    };
    cursor_timestamp(time).is_some_and(|time| valid_wire_time(time.timestamp_millis()))
}

pub(super) async fn checkpoint_preview(
    transaction: &DatabaseTransaction,
    task: &space_task::Model,
    size: CheckpointSize,
) -> Result<AgentCheckpointPreview, TaskError> {
    let checkpoints = CheckpointRepository::builder()
        .connection(transaction)
        .build();
    let names = agent_names(transaction, &[task.space_id]).await?;
    let mut preview = AgentCheckpointPreview {
        items: Vec::new(),
        omitted: checkpoints.count(task.id).await?,
    };
    let mut used = PREVIEW_FRAME.len();
    let mut before = None;
    while preview.omitted > 0 {
        let rows = checkpoints.newest(task.id, before, PREVIEW_CHUNK).await?;
        let Some(last) = rows.last() else { break };
        before = Some((last.created_at, last.id));
        for row in rows {
            let name = agent_name(&names, row.agent_id)?;
            let checkpoint = Checkpoint::try_from((row, name))?;
            let comma = usize::from(!preview.items.is_empty());
            let omitted = preview.omitted - 1;
            used += comma + size(&checkpoint)?;
            if used + omitted.to_string().len() > CHECKPOINT_PREVIEW_MAX_CHARACTERS {
                return Ok(preview);
            }
            preview.items.push(checkpoint);
            preview.omitted = omitted;
        }
    }
    Ok(preview)
}
