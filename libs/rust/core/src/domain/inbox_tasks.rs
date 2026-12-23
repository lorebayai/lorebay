use std::collections::{HashMap, HashSet};

use lorebay_storage::{Scope, ScopeKind, covering_tombstones};
use sea_orm::{ConnectionTrait, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::TaskState;
use super::id::encode_task_id;
use crate::repository::{PersonRequestRepository, TaskRepository};

/// What the Inbox reads of a task an update names.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxTask {
    /// The public task ID.
    pub id: String,
    /// Done, and no review of its result waits on the reader.
    pub new_for_reader: bool,
}

/// Each of `records` that is a task still kept, by the stored ID an update keeps. It checks no
/// access, so pass only records of updates the reader may see.
pub async fn inbox_tasks(
    connection: &impl ConnectionTrait,
    person_id: Uuid,
    records: &[Uuid],
) -> Result<HashMap<Uuid, InboxTask>, DbErr> {
    let tasks = TaskRepository::builder()
        .connection(connection)
        .build()
        .by_ids(records)
        .await?;
    let scopes: Vec<_> = tasks
        .iter()
        .map(|task| Scope::builder().kind(ScopeKind::Record).id(task.id).build())
        .collect();
    let gone: HashSet<_> = covering_tombstones(connection, &scopes)
        .await
        .map_err(|e| DbErr::Custom(e.to_string()))?
        .into_iter()
        .map(|tombstone| tombstone.scope.id)
        .collect();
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
    Ok(tasks
        .into_iter()
        .filter(|task| !gone.contains(&task.id))
        .map(|task| {
            let new_for_reader =
                task.state == TaskState::Done.as_str() && !waiting.contains(&task.id);
            let read = InboxTask {
                id: encode_task_id(task.random_id),
                new_for_reader,
            };
            (task.id, read)
        })
        .collect())
}

/// The stored ID an update keeps for the namespace's task with the public ID `id`.
pub async fn inbox_task_record(
    connection: &impl ConnectionTrait,
    tenant_id: Uuid,
    id: &str,
) -> Result<Option<Uuid>, DbErr> {
    Ok(TaskRepository::builder()
        .connection(connection)
        .build()
        .by_random_id(id)
        .await?
        .filter(|task| task.tenant_id == tenant_id)
        .map(|task| task.id))
}
