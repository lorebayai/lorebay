use lorebay_http::PageSizes;
use sea_orm::DatabaseTransaction;
use serde::Serialize;
use serde_json::Value;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::agent_names_for_caller;
use super::task_marks::{add_agent_marks, checkpoint_slot};
use super::task_results::{checkpoint_results, filter_task_files};
use super::tasks::{checkpoint_page, named_checkpoint, readable_task, task_in_space};
use super::{Checkpoint, PageOptions, PageSizeError, TaskError, TaskTarget};
use crate::entity::space_task;
use crate::repository::CheckpointRepository;
use crate::{Caller, LibraryState};

/// Returns the characters a surface writes for one checkpoint.
pub type CheckpointSize = fn(&Checkpoint) -> anyhow::Result<usize>;

/// A page argument as the caller sent it, checked once the caller may read the record.
#[derive(Clone, Debug)]
pub enum PageArgument {
    Json(Value),
    Text(String),
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(default = None, setter(into)))]
pub struct HistoryPageInput {
    /// 25 when absent and at most 100, unless the server sets other page sizes.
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

/// A task's newest checkpoints, newest first, and how many it left out.
/// The newest is always there; `body_cut` says so when its body is cut to fit.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentCheckpointPreview {
    pub items: Vec<Checkpoint>,
    pub omitted: u64,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body_cut: Option<String>,
}

impl HistoryPageInput {
    fn limit(&self, pages: PageSizes) -> Result<u64, PageSizeError> {
        let limit = match &self.limit {
            None => Some(u64::from(pages.list)),
            Some(PageArgument::Json(value)) => value.as_u64(),
            Some(PageArgument::Text(text)) => text.parse().ok(),
        };
        let limit = limit.ok_or(PageSizeError {
            largest: pages.largest,
        })?;
        PageOptions::new(Some(limit), None, pages).map(|page| page.page_size)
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
            let tx = handle.transaction();
            let pages = state.settings().core.pages;
            let mut history =
                history_page(tx, (caller, state.settings()), &task, (&page, pages)).await?;
            filter_task_files(
                (state, caller),
                handle,
                &task.space_id.to_string(),
                &mut Vec::new(),
                history
                    .items
                    .iter_mut()
                    .filter_map(|checkpoint| checkpoint.result.as_mut())
                    .map(|snapshot| &mut snapshot.result),
            )
            .await?;
            let slots = history.items.iter_mut().map(checkpoint_slot).collect();
            add_agent_marks(state, tx, &caller.tenant_id, slots).await?;
            Ok(history)
        })
        .await
}

const PREVIEW_CHUNK: u64 = 25;
const PREVIEW_FRAME: &str = r#"{"items":[],"omitted":}"#;
const CUT_MEMBER: &str = r#","body_cut":"""#;

async fn history_page(
    transaction: &DatabaseTransaction,
    (caller, settings): (&Caller, &crate::LibrarySettings),
    task: &space_task::Model,
    (page, pages): (&HistoryPageInput, PageSizes),
) -> Result<TaskHistory, TaskError> {
    let options = PageOptions::builder()
        .page_size(page.limit(pages)?)
        .cursor(page.cursor()?.map(str::to_owned))
        .build();
    let count = u64::try_from(task.checkpoint_count).map_err(anyhow::Error::from)?;
    let request = (options, pages.largest);
    let mut page = checkpoint_page(transaction, caller, task, request).await?;
    let refs: Vec<&Checkpoint> = page.items.iter().collect();
    let mut snapshots =
        checkpoint_results(transaction, (caller, settings), task, &refs, None).await?;
    for item in &mut page.items {
        if let Ok(id) = Uuid::parse_str(&item.id) {
            item.result = snapshots.remove(&id);
        }
    }
    Ok(TaskHistory {
        items: page.items,
        count,
        next_cursor: page.next_cursor,
    })
}

pub(super) async fn checkpoint_preview(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    (size, limit): (CheckpointSize, usize),
) -> Result<AgentCheckpointPreview, TaskError> {
    let checkpoints = CheckpointRepository::builder()
        .connection(transaction)
        .build();
    let names = agent_names_for_caller(transaction, &[task.space_id], caller).await?;
    let mut preview = AgentCheckpointPreview {
        items: Vec::new(),
        omitted: u64::try_from(task.checkpoint_count).map_err(anyhow::Error::from)?,
        body_cut: None,
    };
    let mut used = PREVIEW_FRAME.len();
    let mut before = None;
    while preview.omitted > 0 {
        let rows = checkpoints.newest(task.id, before, PREVIEW_CHUNK).await?;
        let Some(last) = rows.last() else { break };
        before = Some((last.created_at, last.id));
        for row in rows {
            let mut checkpoint = named_checkpoint(&names, row)?;
            let comma = usize::from(!preview.items.is_empty());
            let omitted = preview.omitted.saturating_sub(1);
            let digits = omitted.to_string().len();
            let mut taken = comma + size(&checkpoint)?;
            if used + taken + digits > limit {
                if !preview.items.is_empty() {
                    return Ok(preview);
                }
                let room = limit - used - digits;
                let Some((line, cut_size)) = cut_body(&mut checkpoint, room, size)? else {
                    return Ok(preview);
                };
                preview.body_cut = Some(line);
                taken = cut_size;
            }
            used += taken;
            preview.items.push(checkpoint);
            preview.omitted = omitted;
        }
    }
    Ok(preview)
}

/// Cuts the body to its longest start that fits in `room` beside the line that says so.
/// Returns that line and the characters both take, or none when no cut can fit.
fn cut_body(
    checkpoint: &mut Checkpoint,
    room: usize,
    size: CheckpointSize,
) -> anyhow::Result<Option<(String, usize)>> {
    let Some(body) = checkpoint.body.take() else {
        return Ok(None);
    };
    let total = body.chars().count();
    let mut cut_to = |kept: usize| -> anyhow::Result<(String, usize)> {
        checkpoint.body = Some(body.chars().take(kept).collect());
        let line = format!(
            "The newest checkpoint's body is cut to its first {kept} of {total} characters. \
             Read it whole with get_task_history, where it comes last."
        );
        let taken = size(checkpoint)? + CUT_MEMBER.len() + line.len();
        Ok((line, taken))
    };
    // A character takes one to six places in JSON, so the cut is searched for, not counted.
    let (mut fits, mut too_long) = (0, total);
    while too_long - fits > 1 {
        let middle = fits.midpoint(too_long);
        if cut_to(middle)?.1 > room {
            too_long = middle;
        } else {
            fits = middle;
        }
    }
    let cut = cut_to(fits)?;
    Ok((cut.1 <= room).then_some(cut))
}
