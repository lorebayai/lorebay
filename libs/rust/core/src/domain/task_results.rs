use std::collections::HashMap;
use std::slice::from_ref;

use lorebay_types::{SortKey, sha256_hex};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{ConnectionTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, agent_names};
use super::id::primary_key;
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::task_result_sections::{
    ConfidenceLevel, PreparedResultSections, ResultConfidence, insert_decisions, insert_open_notes,
    load_decisions_for_results, load_deliverables_for_results, load_open_notes_for_results,
    resolve_decision_checkpoints, resolve_open_note_checkpoints, resolve_verified_checkpoints,
    snapshot_deliverables,
};
use super::task_verified::{insert_verified_items, load_verified_for_results};
use super::tasks::task_in_space;
use super::{Page, PageOptions, TaskError, TaskResult};
use crate::domain::stored::{require_stored_id, stored_time, wire_time};
use crate::entity::{space_task, space_task_result};
use crate::repository::{
    CheckpointRepository, TaskResultDecisionRepository, TaskResultDeliverableRepository,
    TaskResultOpenNoteRepository, TaskResultRepository, TaskVerifiedItemRepository,
    TaskVerifiedOutcomeRepository,
};
use crate::{CallTarget, Caller, LibraryState, OperationHandle};

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskResultVersion {
    pub version: i64,
    pub result: TaskResult,
    pub person: String,
    pub agent_id: String,
    pub agent_name: String,
    pub created_at: i64,
}

pub async fn read_task_results(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
    options: PageOptions,
) -> Result<Page<TaskResultVersion>, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Space(space),
            async |handle| {
                let task = task_in_space(handle, caller, space, key).await?;
                result_page(handle, caller, &task, options).await
            },
        )
        .await
}

pub(super) async fn upsert_draft_result(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    prepared: PreparedResultSections,
    now: i64,
) -> Result<(), TaskError> {
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    let created_at = stored_time(now.max(wire_time(task.last_activity_at)))?;
    let latest_cp = CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .latest_id_for_task(task.id)
        .await?;
    let (result_id, decision_cps, verified_cps, open_cps) =
        match result_repo.by_task_version(task.id, 0).await? {
            Some(existing) => {
                replace_existing_draft(
                    transaction,
                    caller,
                    existing,
                    (&prepared, latest_cp, created_at),
                )
                .await?
            }
            None => {
                let inserted =
                    insert_draft_row(transaction, caller, task, &prepared, created_at).await?;
                (
                    inserted.id,
                    vec![latest_cp; prepared.decisions.len()],
                    vec![latest_cp; prepared.verified.len()],
                    vec![latest_cp; prepared.open.len()],
                )
            }
        };
    let decisions = prepared.decisions.into_iter().zip(decision_cps).collect();
    let verified = prepared.verified.into_iter().zip(verified_cps).collect();
    let open = prepared.open.into_iter().zip(open_cps).collect();
    insert_decisions(
        transaction,
        (task.tenant_id, result_id),
        decisions,
        created_at,
    )
    .await?;
    insert_verified_items(
        transaction,
        (task.tenant_id, result_id),
        verified,
        created_at,
    )
    .await?;
    insert_open_notes(transaction, (task.tenant_id, result_id), open, created_at).await?;
    Ok(())
}

pub(super) async fn promote_draft_to_done(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
) -> Result<(), TaskError> {
    let headline = task
        .result_headline
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Done task missing result headline"))?;
    let created_at = task
        .ended_at
        .ok_or_else(|| anyhow::anyhow!("Done task missing finish time"))?;
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    let result_id = if let Some(draft) = result_repo.by_task_version(task.id, 0).await? {
        let mut active = draft.into_active_model();
        active.version = Set(task.result_version);
        active.headline = Set(Some(headline));
        active.person_id = Set(require_stored_id(&caller.person_id)?);
        active.agent_id = Set(require_stored_id(caller.agent()?)?);
        active.no_reviewer_yet = Set(false);
        active.created_at = Set(created_at);
        active.updated_at = Set(created_at);
        result_repo.update(active).await?.id
    } else {
        result_repo
            .insert(space_task_result::ActiveModel {
                id: Set(primary_key()),
                tenant_id: Set(task.tenant_id),
                task_id: Set(task.id),
                version: Set(task.result_version),
                headline: Set(Some(headline)),
                next: Set(None),
                confidence_level: Set(None),
                confidence_reason: Set(None),
                person_id: Set(require_stored_id(&caller.person_id)?),
                agent_id: Set(require_stored_id(caller.agent()?)?),
                no_reviewer_yet: Set(false),
                created_at: Set(created_at),
                updated_at: Set(created_at),
            })
            .await?
            .id
    };
    snapshot_deliverables(transaction, task, result_id, created_at).await?;
    Ok(())
}

pub(super) async fn delete_results_for_task(
    transaction: &DatabaseTransaction,
    task_id: Uuid,
) -> Result<(), TaskError> {
    let result_repo = TaskResultRepository::builder()
        .connection(transaction)
        .build();
    let result_ids = result_repo.ids_for_task(task_id).await?;
    if result_ids.is_empty() {
        return Ok(());
    }
    let item_repo = TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build();
    let item_ids = item_repo.ids_for_results(&result_ids).await?;
    TaskVerifiedOutcomeRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_items(&item_ids)
        .await?;
    item_repo.delete_for_results(&result_ids).await?;
    TaskResultDecisionRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_results(&result_ids)
        .await?;
    TaskResultOpenNoteRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_results(&result_ids)
        .await?;
    TaskResultDeliverableRepository::builder()
        .connection(transaction)
        .build()
        .delete_for_results(&result_ids)
        .await?;
    result_repo.delete_for_task(task_id).await?;
    Ok(())
}

pub(super) async fn result_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    task: &space_task::Model,
    options: PageOptions,
) -> Result<Page<TaskResultVersion>, TaskError> {
    options.validate()?;
    let binding = cursor_binding(
        format!("task-results:{}", sha256_hex(&task.id.to_string())),
        1,
        caller,
    );
    let before = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        TaskError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Integer(version) if version > 0 => Some(version),
            _ => return Err(TaskError::InvalidCursor),
        },
        None => None,
    };
    let mut rows = TaskResultRepository::builder()
        .connection(handle.transaction())
        .build()
        .list(&task.id.to_string(), before, options.page_size + 1)
        .await?;
    let has_more = rows.len() > options.page_size as usize;
    rows.truncate(options.page_size as usize);
    let next_cursor = rows
        .last()
        .filter(|_| has_more)
        .map(|row| encode_keyset(&binding, SortKey::Integer(row.version), row.id));
    let items = build_result_versions(handle, caller, task, rows).await?;
    Ok(Page { items, next_cursor })
}

pub(super) async fn hydrate_task_results<C: ConnectionTrait>(
    connection: &C,
    tenant_id: &str,
    task: &space_task::Model,
    rows: &[space_task_result::Model],
    preloaded_agents: Option<&HashMap<Uuid, String>>,
) -> Result<HashMap<Uuid, TaskResult>, TaskError> {
    if rows.is_empty() {
        return Ok(HashMap::new());
    }
    let result_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
    let owned_agents;
    let agents = match preloaded_agents {
        Some(map) => map,
        None => {
            owned_agents = agent_names(connection, &[task.space_id]).await?;
            &owned_agents
        }
    };
    let mut deliverables =
        load_deliverables_for_results(connection, tenant_id, task, rows, agents).await?;
    let mut decisions = load_decisions_for_results(connection, &result_ids).await?;
    let mut verified =
        load_verified_for_results(connection, tenant_id, task.space_id, rows, Some(agents)).await?;
    let mut open_notes = load_open_notes_for_results(connection, &result_ids).await?;
    let mut map = HashMap::with_capacity(rows.len());
    for row in rows {
        let confidence = match (&row.confidence_level, &row.confidence_reason) {
            (Some(level), Some(reason)) => Some(ResultConfidence {
                level: ConfidenceLevel::try_from(level.as_str())?,
                reason: reason.clone(),
            }),
            _ => None,
        };
        let (verified_items, verified_count) = verified.remove(&row.id).unwrap_or_default();
        let result = TaskResult {
            headline: row.headline.clone(),
            deliverables: deliverables.remove(&row.id).unwrap_or_default(),
            decisions: decisions.remove(&row.id).unwrap_or_default(),
            verified: verified_items,
            verified_count,
            open: open_notes.remove(&row.id).unwrap_or_default(),
            next: row.next.clone(),
            confidence,
            empty_sections: Vec::new(),
        }
        .with_empty_sections();
        map.insert(row.id, result);
    }
    Ok(map)
}

async fn replace_existing_draft(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    existing: space_task_result::Model,
    (prepared, latest_cp, created_at): (
        &PreparedResultSections,
        Option<Uuid>,
        DateTimeWithTimeZone,
    ),
) -> Result<
    (
        Uuid,
        Vec<Option<Uuid>>,
        Vec<Option<Uuid>>,
        Vec<Option<Uuid>>,
    ),
    TaskError,
> {
    let id = existing.id;
    let id_slice = from_ref(&id);
    let decision_repo = TaskResultDecisionRepository::builder()
        .connection(transaction)
        .build();
    let verified_repo = TaskVerifiedItemRepository::builder()
        .connection(transaction)
        .build();
    let open_repo = TaskResultOpenNoteRepository::builder()
        .connection(transaction)
        .build();
    let prior_decisions = decision_repo.for_results(id_slice).await?;
    let prior_verified = verified_repo.for_results(id_slice).await?;
    let prior_open = open_repo.for_results(id_slice).await?;
    let decision_cps =
        resolve_decision_checkpoints(&prepared.decisions, &prior_decisions, latest_cp);
    let verified_cps = resolve_verified_checkpoints(&prepared.verified, &prior_verified, latest_cp);
    let open_cps = resolve_open_note_checkpoints(&prepared.open, &prior_open, latest_cp);
    decision_repo.delete_for_results(id_slice).await?;
    verified_repo.delete_for_results(id_slice).await?;
    open_repo.delete_for_results(id_slice).await?;
    let (confidence_level, confidence_reason) = confidence_columns(&prepared.confidence);
    let mut active = existing.into_active_model();
    active.headline = Set(prepared.headline.clone());
    active.next = Set(prepared.next.clone());
    active.confidence_level = Set(confidence_level);
    active.confidence_reason = Set(confidence_reason);
    active.person_id = Set(require_stored_id(&caller.person_id)?);
    active.agent_id = Set(require_stored_id(caller.agent()?)?);
    active.created_at = Set(created_at);
    active.updated_at = Set(created_at);
    TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .update(active)
        .await?;
    Ok((id, decision_cps, verified_cps, open_cps))
}

async fn insert_draft_row(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    prepared: &PreparedResultSections,
    created_at: DateTimeWithTimeZone,
) -> Result<space_task_result::Model, TaskError> {
    let (confidence_level, confidence_reason) = confidence_columns(&prepared.confidence);
    Ok(TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .insert(space_task_result::ActiveModel {
            id: Set(primary_key()),
            tenant_id: Set(task.tenant_id),
            task_id: Set(task.id),
            version: Set(0),
            headline: Set(prepared.headline.clone()),
            next: Set(prepared.next.clone()),
            confidence_level: Set(confidence_level),
            confidence_reason: Set(confidence_reason),
            person_id: Set(require_stored_id(&caller.person_id)?),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            no_reviewer_yet: Set(false),
            created_at: Set(created_at),
            updated_at: Set(created_at),
        })
        .await?)
}

fn confidence_columns(confidence: &Option<ResultConfidence>) -> (Option<String>, Option<String>) {
    match confidence {
        Some(confidence) => (
            Some(confidence.level.as_str().to_owned()),
            Some(confidence.reason.clone()),
        ),
        None => (None, None),
    }
}

async fn build_result_versions(
    handle: OperationHandle<'_>,
    caller: &Caller,
    task: &space_task::Model,
    rows: Vec<space_task_result::Model>,
) -> Result<Vec<TaskResultVersion>, TaskError> {
    let mut ids: Vec<_> = rows.iter().map(|row| row.person_id.to_string()).collect();
    ids.sort_unstable();
    ids.dedup();
    let names = people_names(handle.transaction(), &caller.tenant_id, &ids).await?;
    let agents = agent_names(handle.transaction(), &[task.space_id]).await?;
    let mut hydrated = hydrate_task_results(
        handle.transaction(),
        &caller.tenant_id,
        task,
        &rows,
        Some(&agents),
    )
    .await?;
    rows.into_iter()
        .map(|row| {
            let result = hydrated
                .remove(&row.id)
                .ok_or_else(|| anyhow::anyhow!("Missing hydrated task result {}", row.id))?;
            Ok(TaskResultVersion {
                version: row.version,
                result,
                person: names
                    .get(&row.person_id.to_string())
                    .cloned()
                    .ok_or_else(|| anyhow::anyhow!("Missing result person name"))?,
                agent_id: row.agent_id.to_string(),
                agent_name: agent_name(&agents, row.agent_id)?,
                created_at: wire_time(row.created_at),
            })
        })
        .collect()
}
