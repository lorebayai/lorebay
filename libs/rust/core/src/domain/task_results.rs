use lorebay_types::{SortKey, sha256_hex};
use sea_orm::{DatabaseTransaction, Set};
use serde::Serialize;
use typed_builder::TypedBuilder;

use super::agent_names::{agent_name, agent_names};
use super::id::primary_key;
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::people::people_names;
use super::task_verified::{VerifiedItemInput, insert_verified_items, load_verified_for_results};
use super::tasks::task_in_space;
use super::{Page, PageOptions, TaskError, TaskResult};
use crate::domain::stored::{require_stored_id, wire_time};
use crate::entity::{space_task, space_task_result};
use crate::repository::TaskResultRepository;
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

pub(super) async fn record_result(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &space_task::Model,
    verified: Vec<VerifiedItemInput>,
) -> Result<(), TaskError> {
    let headline = task
        .result_headline
        .clone()
        .ok_or_else(|| anyhow::anyhow!("Done task missing result headline"))?;
    let created_at = task
        .ended_at
        .ok_or_else(|| anyhow::anyhow!("Done task missing finish time"))?;
    let inserted = TaskResultRepository::builder()
        .connection(transaction)
        .build()
        .insert(space_task_result::ActiveModel {
            id: Set(primary_key()),
            task_id: Set(task.id),
            version: Set(task.result_version),
            headline: Set(headline),
            result: Set(task.result.clone()),
            person_id: Set(require_stored_id(&caller.person_id)?),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            no_reviewer_yet: Set(false),
            created_at: Set(created_at),
            updated_at: Set(created_at),
        })
        .await?;
    insert_verified_items(transaction, inserted.id, verified, created_at).await?;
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
    let mut verified = load_verified_for_results(
        handle.transaction(),
        &caller.tenant_id,
        task.space_id,
        &rows,
        Some(&agents),
    )
    .await?;
    rows.into_iter()
        .map(|row| {
            let mut result = TaskResult::from_stored(Some(row.headline), row.result);
            if let Some((items, count)) = verified.remove(&row.id) {
                result.set_verified(items, count);
            }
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
