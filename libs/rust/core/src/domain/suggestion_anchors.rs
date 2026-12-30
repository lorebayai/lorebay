use std::collections::{BTreeSet, HashMap, HashSet};
use std::slice::from_ref;

use lorebay_messages::{Value, message};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::encode_task_id;
use super::key::{KeyKind, format_key};
use super::space_files::FileVisibility;
use super::suggestions::{SuggestionAnchor, SuggestionAnchorInput};
use super::task_outline::ordinal;
use super::tasks::{TaskError, current_result_versions};
use crate::entity::{space_member_suggestion_anchor as anchor, space_task, space_task_result};
use crate::messages;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, CheckpointRepository, PersonRequestRepository,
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
    #[builder(default = None)]
    pub live_revisions: Option<HashSet<i64>>,
}

impl AnchorRecord {
    fn has_revision(&self, revision: i64) -> bool {
        match &self.live_revisions {
            Some(live) => live.contains(&revision),
            None => revision >= 1 && revision <= self.revision,
        }
    }
}

pub(super) async fn anchor_records(
    tx: &impl ConnectionTrait,
    task: &space_task::Model,
) -> Result<Vec<AnchorRecord>, DbErr> {
    Ok(
        anchor_records_for_tasks(tx, task.tenant_id, from_ref(&task))
            .await?
            .remove(&task.id)
            .unwrap_or_default(),
    )
}

pub(super) async fn anchor_records_for_tasks(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    tasks: &[&space_task::Model],
) -> Result<HashMap<Uuid, Vec<AnchorRecord>>, DbErr> {
    if tasks.is_empty() {
        return Ok(HashMap::new());
    }
    let mut records: HashMap<Uuid, Vec<AnchorRecord>> = tasks
        .iter()
        .map(|task| {
            let key = format_key(KeyKind::Task, task.number);
            (
                task.id,
                vec![AnchorRecord {
                    id: task.id,
                    wire_id: encode_task_id(task.random_id),
                    key: Some(key.clone()),
                    kind: "task",
                    revision: task.result_version.max(1),
                    label: key,
                    current: true,
                    live_revisions: None,
                }],
            )
        })
        .collect();
    let space_ids: Vec<Uuid> = tasks
        .iter()
        .map(|task| task.space_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let task_ids: Vec<Uuid> = tasks.iter().map(|task| task.id).collect();
    add_file_records(tx, tenant_id, (&space_ids, &task_ids), &mut records).await?;
    add_checkpoint_records(tx, tenant_id, &task_ids, &mut records).await?;
    let requests = PersonRequestRepository::builder()
        .connection(tx)
        .build()
        .for_tasks(tenant_id, &task_ids)
        .await?;
    for row in requests {
        let (Some(task_id), Some(number)) = (row.from_task_id, row.number) else {
            continue;
        };
        let key = format_key(KeyKind::Request, number);
        records.entry(task_id).or_default().push(AnchorRecord {
            id: row.id,
            wire_id: row.id.to_string(),
            key: Some(key.clone()),
            kind: "request",
            revision: 1,
            label: key,
            current: true,
            live_revisions: None,
        });
    }
    add_result_records(tx, tasks, &task_ids, &mut records).await?;
    Ok(records)
}

async fn add_file_records(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    (space_ids, task_ids): (&[Uuid], &[Uuid]),
    records: &mut HashMap<Uuid, Vec<AnchorRecord>>,
) -> Result<(), DbErr> {
    let files = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .completed_for_tasks_across_spaces(tenant_id, space_ids, task_ids)
        .await?;
    if files.is_empty() {
        return Ok(());
    }
    let visibility = FileVisibility::load_for_search(tx, &files).await?;
    let uploaded_ids: Vec<Uuid> = files
        .iter()
        .filter(|file| {
            file.task_id.is_some() && file.link_address.is_none() && visibility.visible(file)
        })
        .map(|file| file.id)
        .collect();
    let mut live_revisions = if uploaded_ids.is_empty() {
        HashMap::new()
    } else {
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .live_numbers_for_files(tenant_id, &uploaded_ids)
            .await?
    };
    for file in files {
        let Some(task_id) = file.task_id else {
            continue;
        };
        if !visibility.visible(&file) {
            continue;
        }
        let revision = visibility
            .version(file.id)
            .and_then(|version| version.version_number)
            .unwrap_or(1);
        let live_revisions = file
            .link_address
            .is_none()
            .then(|| live_revisions.remove(&file.id).unwrap_or_default());
        let key = format_key(KeyKind::File, file.number);
        records.entry(task_id).or_default().push(AnchorRecord {
            id: file.id,
            wire_id: file.id.to_string(),
            key: Some(key.clone()),
            kind: "file",
            revision,
            label: key,
            current: true,
            live_revisions,
        });
    }
    Ok(())
}

async fn add_result_records(
    tx: &impl ConnectionTrait,
    tasks: &[&space_task::Model],
    task_ids: &[Uuid],
    records: &mut HashMap<Uuid, Vec<AnchorRecord>>,
) -> Result<(), DbErr> {
    let results = TaskResultRepository::builder()
        .connection(tx)
        .build()
        .for_tasks(task_ids)
        .await?;
    if results.is_empty() {
        return Ok(());
    }
    let mut by_task: HashMap<Uuid, Vec<&space_task_result::Model>> = HashMap::new();
    let mut result_meta: HashMap<Uuid, (Uuid, i64)> = HashMap::new();
    let mut ids = Vec::with_capacity(results.len());
    for result in &results {
        by_task.entry(result.task_id).or_default().push(result);
        result_meta.insert(result.id, (result.task_id, result.version));
        ids.push(result.id);
    }
    let current_versions: HashMap<Uuid, Option<i64>> = tasks
        .iter()
        .map(|task| {
            let task_results = by_task.get(&task.id).map_or(&[][..], Vec::as_slice);
            let current = current_result_versions(task)
                .find(|version| task_results.iter().any(|row| row.version == *version));
            (task.id, current)
        })
        .collect();
    let context = ResultSectionContext {
        result_meta: &result_meta,
        current_versions: &current_versions,
        ids: &ids,
    };
    add_result_section_records(tx, context, records).await
}

struct ResultSectionContext<'a> {
    result_meta: &'a HashMap<Uuid, (Uuid, i64)>,
    current_versions: &'a HashMap<Uuid, Option<i64>>,
    ids: &'a [Uuid],
}

async fn add_result_section_records(
    tx: &impl ConnectionTrait,
    context: ResultSectionContext<'_>,
    records: &mut HashMap<Uuid, Vec<AnchorRecord>>,
) -> Result<(), DbErr> {
    let ResultSectionContext {
        result_meta,
        current_versions,
        ids,
    } = context;
    let decisions = TaskResultDecisionRepository::builder()
        .connection(tx)
        .build()
        .for_results(ids)
        .await?;
    for row in decisions {
        let Some(&(task_id, version)) = result_meta.get(&row.task_result_id) else {
            continue;
        };
        let current = current_versions.get(&task_id).copied().flatten() == Some(version);
        records.entry(task_id).or_default().push(AnchorRecord {
            id: row.id,
            wire_id: row.id.to_string(),
            key: None,
            kind: "decision",
            revision: 1,
            label: decision_label(row.number, version),
            current,
            live_revisions: None,
        });
    }
    let verified = TaskVerifiedItemRepository::builder()
        .connection(tx)
        .build()
        .for_results(ids)
        .await?;
    for row in verified {
        let Some(&(task_id, version)) = result_meta.get(&row.task_result_id) else {
            continue;
        };
        let current = current_versions.get(&task_id).copied().flatten() == Some(version);
        let key = format_key(KeyKind::VerifiedItem, row.number);
        records.entry(task_id).or_default().push(AnchorRecord {
            id: row.id,
            wire_id: row.id.to_string(),
            key: Some(key.clone()),
            kind: "verified_item",
            revision: 1,
            label: key,
            current,
            live_revisions: None,
        });
    }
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
            if !record.has_revision(revision) {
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
            let available = record.is_some_and(|record| record.has_revision(anchor.revision));
            let key = record.and_then(|record| record.key.clone());
            let label =
                record.map_or_else(|| anchor.key_kind.clone(), |record| record.label.clone());
            let words = match current.filter(|_| available) {
                Some(revision) if revision > anchor.revision => message!(
                    messages,
                    "core-suggestion-anchor-behind",
                    label = Value::Text(label.clone()),
                    selected = Value::Number(anchor.revision),
                    current = Value::Number(revision)
                )
                .english(),
                Some(revision) if revision == anchor.revision => message!(
                    messages,
                    "core-suggestion-anchor-current",
                    label = Value::Text(label.clone()),
                    revision = Value::Number(revision)
                )
                .english(),
                None | Some(_) => message!(
                    messages,
                    "core-suggestion-anchor-outdated",
                    label = Value::Text(label.clone())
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
    tenant_id: Uuid,
    task_ids: &[Uuid],
    records: &mut HashMap<Uuid, Vec<AnchorRecord>>,
) -> Result<(), DbErr> {
    let checkpoints = CheckpointRepository::builder()
        .connection(tx)
        .build()
        .for_tasks(tenant_id, task_ids)
        .await?;
    for row in checkpoints {
        records.entry(row.task_id).or_default().push(AnchorRecord {
            id: row.id,
            wire_id: row.id.to_string(),
            key: None,
            kind: "checkpoint",
            revision: 1,
            label: checkpoint_label(row.chapter),
            current: true,
            live_revisions: None,
        });
    }
    Ok(())
}

pub(super) fn checkpoint_label(number: i64) -> String {
    message!(
        messages,
        "core-suggestion-checkpoint",
        number = Value::Number(number)
    )
    .english()
}

pub(super) fn decision_label(number: i64, version: i64) -> String {
    let number = Value::Text(ordinal(usize::try_from(number).unwrap_or_default()));
    if version == 0 {
        message!(messages, "core-suggestion-decision-draft", number = number).english()
    } else {
        message!(
            messages,
            "core-suggestion-decision",
            number = number,
            version = Value::Number(version)
        )
        .english()
    }
}

#[cfg(test)]
mod tests {
    use super::decision_label;

    #[test]
    fn decision_label_uses_draft_phrasing_for_version_zero() {
        assert_eq!(decision_label(1, 0), "the 1st decision so far");
        assert_eq!(decision_label(1, 1), "the 1st decision of v1");
    }
}
