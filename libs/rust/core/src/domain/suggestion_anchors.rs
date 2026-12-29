use std::collections::{HashMap, HashSet};
use std::slice::from_ref;

use lorebay_messages::{Value, message};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::suggestions::{SuggestionAnchor, SuggestionAnchorInput};
use super::task_outline::ordinal;
use super::tasks::TaskError;
use crate::entity::{space_member_suggestion_anchor as anchor, space_task};
use crate::messages;
use crate::repository::{
    AgentFileRepository, CheckpointRepository, PersonRequestRepository,
    TaskResultDecisionRepository, TaskResultRepository, TaskVerifiedItemRepository,
};

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct AnchorRecord {
    pub id: Uuid,
    pub wire_id: String,
    pub key: Option<String>,
    pub kind: &'static str,
    pub revision: i64,
    pub label: String,
    pub current: bool,
}

pub(super) async fn anchor_records(
    tx: &impl ConnectionTrait,
    task: &space_task::Model,
) -> Result<Vec<AnchorRecord>, DbErr> {
    let mut records = vec![AnchorRecord {
        id: task.id,
        wire_id: encode_task_id(task.random_id),
        key: Some(format_key(KeyKind::Task, task.number)),
        kind: "task",
        revision: task.result_version.max(1),
        label: format_key(KeyKind::Task, task.number),
        current: true,
    }];
    let files = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .completed_for_task(task.space_id, task.id)
        .await?;
    records.extend(files.into_iter().map(|file| AnchorRecord {
        id: file.id,
        wire_id: file.id.to_string(),
        key: Some(format_key(KeyKind::File, file.number)),
        kind: "file",
        revision: file.latest_version.unwrap_or(1),
        label: format_key(KeyKind::File, file.number),
        current: true,
    }));
    add_checkpoint_records(tx, task, &mut records).await?;
    let requests = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .for_task(task.tenant_id, task.id)
        .await?;
    records.extend(requests.into_iter().filter_map(|row| {
        Some(AnchorRecord {
            id: row.id,
            wire_id: row.id.to_string(),
            key: row.number.map(|n| format_key(KeyKind::Request, n)),
            kind: "request",
            revision: 1,
            label: format_key(KeyKind::Request, row.number?),
            current: true,
        })
    }));
    add_result_records(tx, task, &mut records).await?;
    Ok(records)
}

async fn add_result_records(
    tx: &impl ConnectionTrait,
    task: &space_task::Model,
    records: &mut Vec<AnchorRecord>,
) -> Result<(), DbErr> {
    let results = TaskResultRepository::builder()
        .connection(tx)
        .build()
        .for_tasks(from_ref(&task.id))
        .await?;
    let versions: HashMap<_, _> = results
        .iter()
        .map(|result| (result.id, result.version))
        .collect();
    let ids = results
        .into_iter()
        .map(|result| result.id)
        .collect::<Vec<_>>();
    let current_version = if task.state == "done" {
        task.result_version
    } else {
        0
    };
    let decisions = TaskResultDecisionRepository::builder()
        .connection(tx)
        .build()
        .for_results(&ids)
        .await?;
    records.extend(decisions.into_iter().map(|row| {
        AnchorRecord {
            id: row.id,
            wire_id: row.id.to_string(),
            key: None,
            kind: "decision",
            revision: 1,
            label: message!(
                messages,
                "core-suggestion-decision",
                number = Value::Text(ordinal(usize::try_from(row.number).unwrap_or_default())),
                version = Value::Number(versions.get(&row.task_result_id).copied().unwrap_or(0))
            )
            .english(),
            current: versions.get(&row.task_result_id) == Some(&current_version),
        }
    }));
    let verified = TaskVerifiedItemRepository::builder()
        .connection(tx)
        .build()
        .for_results(&ids)
        .await?;
    records.extend(verified.into_iter().map(|row| AnchorRecord {
        id: row.id,
        wire_id: row.id.to_string(),
        key: Some(format_key(KeyKind::VerifiedItem, row.number)),
        kind: "verified_item",
        revision: 1,
        label: format_key(KeyKind::VerifiedItem, row.number),
        current: versions.get(&row.task_result_id) == Some(&current_version),
    }));
    Ok(())
}

pub(super) fn selected_anchors(
    records: &[AnchorRecord],
    input: Vec<SuggestionAnchorInput>,
) -> Result<Vec<AnchorRecord>, TaskError> {
    let mut seen = HashSet::new();
    input
        .into_iter()
        .map(|input| {
            let mut record = records
                .iter()
                .find(|row| {
                    row.wire_id == input.record || row.key.as_deref() == Some(input.record.as_str())
                })
                .cloned()
                .ok_or_else(invalid_anchor)?;
            let revision = input.revision.unwrap_or(record.revision);
            if revision < 1 || revision > record.revision {
                return Err(invalid_anchor());
            }
            record.revision = revision;
            Ok(record)
        })
        .filter(|row| {
            row.as_ref().is_err()
                || row
                    .as_ref()
                    .is_ok_and(|row| seen.insert((row.id, row.revision)))
        })
        .collect()
}

pub(super) fn visible_anchors<'a>(
    records: &[AnchorRecord],
    anchors: impl Iterator<Item = &'a anchor::Model>,
) -> Vec<SuggestionAnchor> {
    anchors
        .map(|anchor| {
            let record = records
                .iter()
                .find(|record| Some(record.id) == anchor.record_id);
            let current = record
                .filter(|record| record.current)
                .map(|record| record.revision);
            let key = record.and_then(|record| record.key.clone());
            let label =
                record.map_or_else(|| anchor.key_kind.clone(), |record| record.label.clone());
            let words = match current {
                None => message!(
                    messages,
                    "core-suggestion-anchor-outdated",
                    label = Value::Text(label.clone())
                )
                .english(),
                Some(revision) if revision != anchor.revision => message!(
                    messages,
                    "core-suggestion-anchor-behind",
                    label = Value::Text(label.clone()),
                    selected = Value::Number(anchor.revision),
                    current = Value::Number(revision)
                )
                .english(),
                Some(revision) => message!(
                    messages,
                    "core-suggestion-anchor-current",
                    label = Value::Text(label.clone()),
                    revision = Value::Number(revision)
                )
                .english(),
            };
            SuggestionAnchor {
                record: record.map_or_else(
                    || {
                        anchor
                            .record_id
                            .map_or_else(String::new, |id| id.to_string())
                    },
                    |record| record.wire_id.clone(),
                ),
                key,
                kind: anchor.key_kind.clone(),
                revision: anchor.revision,
                current_revision: current,
                words,
            }
        })
        .collect()
}

fn invalid_anchor() -> TaskError {
    TaskError::Validation {
        field: "on",
        code: "invalid",
        detail: message!(messages, "core-suggestion-anchor-invalid"),
    }
}

async fn add_checkpoint_records(
    tx: &impl ConnectionTrait,
    task: &space_task::Model,
    records: &mut Vec<AnchorRecord>,
) -> Result<(), DbErr> {
    let checkpoints = CheckpointRepository::builder()
        .connection(tx)
        .build()
        .for_task(task.tenant_id, task.id)
        .await?;
    records.extend(checkpoints.into_iter().map(|row| {
        AnchorRecord {
            id: row.id,
            wire_id: row.id.to_string(),
            key: None,
            kind: "checkpoint",
            revision: 1,
            label: message!(
                messages,
                "core-suggestion-checkpoint",
                number = Value::Number(row.chapter)
            )
            .english(),
            current: true,
        }
    }));
    Ok(())
}
