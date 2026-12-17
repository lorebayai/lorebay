use sea_orm::DatabaseTransaction;
use serde::Serialize;
use typed_builder::TypedBuilder;

use super::agent_names::{agent_name, agent_names};
use super::{Checkpoint, TaskError};
use crate::entity::space_task;
use crate::repository::CheckpointRepository;

/// The most characters a checkpoint preview takes on the surface that returns it.
pub const CHECKPOINT_PREVIEW_MAX_CHARACTERS: usize = 20_000;

const PREVIEW_CHUNK: u64 = 25;
const PREVIEW_FRAME: &str = r#"{"items":[],"omitted":}"#;

/// Returns the characters a surface writes for one checkpoint.
pub type CheckpointSize = fn(&Checkpoint) -> anyhow::Result<usize>;

/// A task's newest checkpoints, newest first, and how many older ones didn't fit.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentCheckpointPreview {
    pub items: Vec<Checkpoint>,
    pub omitted: u64,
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
