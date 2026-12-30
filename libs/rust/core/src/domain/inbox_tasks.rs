use std::collections::{HashMap, HashSet};

use anyhow::Result;
use lorebay_storage::{Scope, ScopeKind, covering_tombstones};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::id::encode_task_id;
use super::live::readable_live_tasks_by_policy;
use super::space_access::readable_space_roles;
use super::{InboxScope, TaskState, is_sent_back};
use crate::entity::space_task;
use crate::events::tombstone_read_error;
use crate::repository::{
    KnowledgeRepository, PersonRequestRepository, TaskRepository, TaskResultRepository,
};
use crate::{Caller, CallerPolicy, LibraryState};

/// What the Inbox reads of a task an update names.
#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct InboxTask {
    /// The public task ID.
    pub id: String,
    pub title: String,
    /// Done, with a result neither sent back nor waiting on the reader's review.
    pub new_for_reader: bool,
    /// A review of its result waits on the reader.
    pub result_waits: bool,
}

/// What the Inbox reads of the records its updates keep by stored ID.
#[derive(Default)]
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
    project_inbox_records(connection, person_id, records, tasks).await
}

/// Projects Inbox records after checking task access for the current reader.
pub async fn read_inbox_records_in(
    tx: &DatabaseTransaction,
    (state, caller): (&LibraryState, &Caller),
    scope: &InboxScope,
    records: &[Uuid],
) -> Result<InboxRecords> {
    read_inbox_records_by_policy(tx, (state.caller_policy(), caller), scope, records).await
}

/// Projects records as an authorized recipient using the caller policy of their Host.
pub async fn read_inbox_records_by_policy(
    tx: &DatabaseTransaction,
    (policy, caller): (&dyn CallerPolicy, &Caller),
    scope: &InboxScope,
    records: &[Uuid],
) -> Result<InboxRecords> {
    let mut tasks = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(records)
        .await?;
    let spaces = scope.visible_space_ids();
    tasks.retain(|task| task.tenant_id == scope.tenant_id && spaces.contains(&task.space_id));
    if !tasks.is_empty() {
        let mut spaces: Vec<_> = tasks.iter().map(|task| task.space_id).collect();
        spaces.sort_unstable();
        spaces.dedup();
        let roles = readable_space_roles(tx, caller, &spaces).await?;
        tasks.retain(|task| roles.contains_key(&task.space_id));
        let allowed = readable_live_tasks_by_policy(policy, tx, Some(caller), &tasks).await?;
        tasks.retain(|task| allowed.contains(&task.id));
    }
    Ok(project_inbox_records(tx, scope.person_id, records, tasks).await?)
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

async fn project_inbox_records(
    connection: &impl ConnectionTrait,
    person_id: Uuid,
    records: &[Uuid],
    tasks: Vec<space_task::Model>,
) -> Result<InboxRecords, DbErr> {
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
    let sent_back: HashSet<_> = TaskResultRepository::builder()
        .connection(connection)
        .build()
        .latest_for_tasks(&ids)
        .await?
        .into_values()
        .filter(|result| is_sent_back(&result.review_state))
        .map(|result| result.task_id)
        .collect();
    let tasks = tasks
        .into_iter()
        .filter(|task| !gone.contains(&task.id))
        .map(|task| {
            let result_waits = waiting.contains(&task.id);
            let new_for_reader = task.state == TaskState::Done.as_str()
                && !result_waits
                && !sent_back.contains(&task.id);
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

async fn tombstoned(
    connection: &impl ConnectionTrait,
    records: &[Uuid],
) -> Result<HashSet<Uuid>, DbErr> {
    let scopes: Vec<_> = records
        .iter()
        .flat_map(|&id| {
            [
                Scope::builder().kind(ScopeKind::Record).id(id).build(),
                Scope::builder().kind(ScopeKind::File).id(id).build(),
            ]
        })
        .collect();
    Ok(covering_tombstones(connection, &scopes)
        .await
        .map_err(tombstone_read_error)?
        .into_iter()
        .map(|tombstone| tombstone.scope.id)
        .collect())
}
