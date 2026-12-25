use std::collections::{HashMap, HashSet};

use lorebay_storage::{Scope, ScopeKind, covering_tombstones};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::TaskState;
use super::id::encode_task_id;
use crate::events::tombstone_read_error;
use crate::repository::{KnowledgeRepository, PersonRequestRepository, TaskRepository};

/// What the Inbox reads of a task an update names.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxTask {
    /// The public task ID.
    pub id: String,
    pub title: String,
    /// Done, and no review of its result waits on the reader.
    pub new_for_reader: bool,
    /// A review of its result waits on the reader.
    pub result_waits: bool,
}

/// What the Inbox reads of the records its updates keep by stored ID.
pub struct InboxRecords {
    /// Each record that is a task still kept.
    pub tasks: HashMap<Uuid, InboxTask>,
    /// The records removed or erased since.
    pub gone: HashSet<Uuid>,
}

/// Reads `records`. It checks no access, so pass only records of updates the reader may see.
pub async fn inbox_records(
    connection: &impl ConnectionTrait,
    person_id: Uuid,
    records: &[Uuid],
) -> Result<InboxRecords, DbErr> {
    let tasks = TaskRepository::builder()
        .connection(connection)
        .build()
        .by_ids(records)
        .await?;
    let entries = KnowledgeRepository::builder()
        .connection(connection)
        .build()
        .by_ids(records)
        .await?;
    let mut gone = tombstoned(connection, records).await?;
    gone.extend(
        entries
            .into_iter()
            .filter(|entry| entry.deleted_at.is_some())
            .map(|entry| entry.id),
    );
    let ids: Vec<_> = tasks.iter().map(|task| task.id).collect();
    let waiting: HashSet<_> = PersonRequestRepository::builder()
        .connection(connection)
        .build()
        .open_results_for_tasks(&ids)
        .await?
        .into_iter()
        .filter(|request| request.waits_on == Some(person_id))
        .filter_map(|request| request.from_task_id)
        .collect();
    let tasks = tasks
        .into_iter()
        .filter(|task| !gone.contains(&task.id))
        .map(|task| {
            let result_waits = waiting.contains(&task.id);
            let new_for_reader = task.state == TaskState::Done.as_str() && !result_waits;
            let read = InboxTask {
                id: encode_task_id(task.random_id),
                title: task.title,
                new_for_reader,
                result_waits,
            };
            (task.id, read)
        })
        .collect();
    Ok(InboxRecords { tasks, gone })
}

/// The stored ID an update keeps for the namespace's task with the public ID `id`, while kept.
pub async fn inbox_task_record(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    id: &str,
) -> Result<Option<Uuid>, DbErr> {
    let task = TaskRepository::builder()
        .connection(connection)
        .build()
        .by_random_id(id)
        .await?
        .filter(|task| task.tenant_id == tenant_id);
    let Some(task) = task else {
        return Ok(None);
    };
    let gone = tombstoned(connection, &[task.id]).await?;
    Ok((!gone.contains(&task.id)).then_some(task.id))
}

async fn tombstoned(
    connection: &impl ConnectionTrait,
    records: &[Uuid],
) -> Result<HashSet<Uuid>, DbErr> {
    let scopes: Vec<_> = records
        .iter()
        .map(|&id| Scope::builder().kind(ScopeKind::Record).id(id).build())
        .collect();
    Ok(covering_tombstones(connection, &scopes)
        .await
        .map_err(tombstone_read_error)?
        .into_iter()
        .map(|tombstone| tombstone.scope.id)
        .collect())
}
