use std::time::{Duration, SystemTime};

use std::collections::HashMap;
use std::iter::empty;
use std::slice::from_ref;

use lorebay_http::ApiTime;
use lorebay_storage::PurgeClass;
use lorebay_types::{CursorBinding, Secret, SortKey, sha256_hex};
use sea_orm::{ActiveModelTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::ser::SerializeMap;
use serde::{Serialize, Serializer};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_files::{agent_file_refs, link_person_names};
use super::agent_names::{agent_name, agent_names};
use super::id::{decode_task_id, encode_task_id, primary_key, random_task_id};
use super::key::{KeyKind, format_key};
use super::pagination::{
    Page, PageOptions, PageSizeError, cursor_binding, decode_keyset, encode_keyset,
};
use super::people::{people_names, person_by_username};
use super::space_access::{
    READ_ROLES, SpaceAccessError, WRITE_ROLES, check_active_person, check_space,
};
use super::spaces::{SpaceIdentity, space_identity};
use super::task_access::{TaskAccessError, TaskAction, TaskCheck, check_task, resolve_task};
use super::task_list::summaries;
use super::task_results::{record_result, result_page};
use super::task_state::{TASK_REASON_MAX_CHARACTERS, change_state, validate_reason_characters};
use super::{
    AgentFile, CHECKPOINT_MAX_CHARACTERS, CallerError, CheckpointBody, CheckpointHeadline,
    CheckpointSteps, NewCheckpoint, TaskFilterError, TaskFilters, TaskGroup, TaskKeyword,
    TaskResult, TaskResultVersion, TaskState, TaskTextError, TaskTitle,
};
use crate::domain::stored::{require_stored_id, stored_time, valid_wire_time, wire_time};
use crate::entity::{
    space, space_checkpoint as checkpoint, space_person_request, space_task as task,
};
use crate::operation::OperationAccess;
use crate::operation::{object_ref, object_refs};
use crate::repository::{
    AgentFileRepository, CheckpointRepository, NamespaceTaskAfter, NamespaceTaskQuery,
    PersonRequestRepository, SpaceRepository, TaskAfter, TaskListFilter, TaskRepository,
};
use crate::{
    AgentIdentity, CallContext, CallOperation, CallTarget, Caller, LibraryState, OperationHandle,
    TargetKind, TextSanitizer, Write, WriteOperation,
};

pub(super) const LIST_TASKS: &str = "list_tasks";

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum TaskError {
    #[error(transparent)]
    Access(#[from] TaskAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error("{0}")]
    CancelPreview(String),
    #[error("Checkpoint not found")]
    CheckpointNotFound,
    #[error("{key}'s checkpoint is {} characters; the limit is {}. Store the rest as a file.", super::format_count(*actual), super::format_count(*limit))]
    CheckpointTooLong {
        key: String,
        actual: usize,
        limit: usize,
    },
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    Filter(#[from] TaskFilterError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error(transparent)]
    InvalidPageSize(#[from] PageSizeError),
    #[error(
        "A one-line reason of 1 to 2000 characters without NUL bytes is required for failed and canceled; other states take no reason."
    )]
    InvalidReason,
    #[error(transparent)]
    NoChanges(#[from] TaskChangeError),
    #[error("{0}")]
    NotAbandoned(String),
    #[error("Task not found")]
    NotFound,
    #[error("The result version changed; read the latest result before updating it")]
    ResultChanged,
    #[error("{error}")]
    Text {
        field: &'static str,
        error: TaskTextError,
    },
}

/// An active task belonging to the reader's party, with its current space identity.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NamespaceTaskSummary {
    pub space: SpaceIdentity,
    pub summary: TaskSummary,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CreatedTask {
    pub parent: Option<ParentTask>,
    pub task_title: String,
    pub key: String,
    pub task_id: Secret<String>,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    pub claim: Option<super::TaskClaim>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct ParentTask {
    pub task_id: Secret<String>,
    pub key: String,
}

impl From<&task::Model> for ParentTask {
    fn from(task: &task::Model) -> Self {
        Self {
            task_id: Secret::from(encode_task_id(task.random_id)),
            key: format_key(KeyKind::Task, task.number),
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Checkpoint {
    pub id: String,
    pub at: i64,
    pub agent: AgentIdentity,
    pub headline: String,
    pub body: Option<String>,
    pub steps: Option<CheckpointSteps>,
    pub chapter: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct CheckpointAdded {
    pub task_id: Secret<String>,
    pub key: String,
    pub title: String,
    pub checkpoint: Checkpoint,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LatestCheckpoint {
    pub headline: String,
    pub at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Task {
    pub claim: Option<super::TaskClaim>,
    pub flags: Vec<super::TaskFlag>,
    pub parent: Option<ParentTask>,
    pub agent_name: Option<String>,
    pub planner_agent_name: Option<String>,
    pub state_changed_agent_name: Option<String>,
    pub holder_id: Option<String>,
    pub key: String,
    pub task_id: Secret<String>,
    pub title: String,
    pub state: TaskState,
    pub group: Option<TaskGroup>,
    pub person: String,
    pub agent_id: Option<String>,
    pub holder: Option<String>,
    pub state_reason: Option<String>,
    pub state_changed_by: Option<String>,
    pub state_changed_agent_id: Option<String>,
    pub state_changed_at: i64,
    pub planner: Option<String>,
    pub planner_agent_id: Option<String>,
    pub result: String,
    pub result_version: i64,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub ended_at: Option<i64>,
    pub last_activity_at: i64,
    pub latest_checkpoint: Option<LatestCheckpoint>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskChanges {
    pub title: Option<TaskTitle>,
    pub state: Option<TaskState>,
    #[builder(default = None)]
    pub state_reason: Option<String>,
    pub result: Option<TaskResult>,
    #[builder(default = None)]
    pub result_version: Option<i64>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskRead {
    pub waiting_requests: Vec<TaskWaitingRequest>,
    pub space: SpaceIdentity,
    pub task: Task,
    pub outline: Option<Page<Checkpoint>>,
    pub files: Vec<AgentFile>,
    pub results: Option<Page<TaskResultVersion>>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskWaitingPerson {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskWaitingRequest {
    pub id: String,
    pub key: String,
    pub kind: String,
    pub waits_on: Option<TaskWaitingPerson>,
    pub asked_at: ApiTime,
}

#[derive(Clone, Debug)]
pub struct TaskWrite {
    pub read: TaskRead,
    pub removed: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum TaskInclude {
    Outline(PageOptions),
    Results(PageOptions),
}

#[derive(Debug, Error)]
#[error("Provide a title, state or result; result_version requires a result.")]
pub struct TaskChangeError;

impl TaskChangeError {
    pub const FIELD: &str = "body";
    pub const FIELD_CODE: &str = "required";
}

impl TaskChanges {
    pub fn validate(&self) -> Result<(), TaskChangeError> {
        if (self.title.is_none() && self.state.is_none() && self.result.is_none())
            || (self.result.is_none() && self.result_version.is_some())
        {
            return Err(TaskChangeError);
        }
        Ok(())
    }
}

impl From<(task::Model, Option<ParentTask>)> for CreatedTask {
    fn from((task, parent): (task::Model, Option<ParentTask>)) -> Self {
        Self {
            parent,
            removed: Vec::new(),
            claim: task.claim_lapses_at.map(|at| super::TaskClaim {
                lapses_at: wire_time(at),
                lapsed: false,
            }),
            task_title: task.title,
            key: format_key(KeyKind::Task, task.number),
            task_id: Secret::from(encode_task_id(task.random_id)),
        }
    }
}

impl TryFrom<(task::Model, String, Option<ParentTask>)> for Task {
    type Error = DbErr;

    fn try_from(
        (task, person, parent): (task::Model, String, Option<ParentTask>),
    ) -> Result<Self, Self::Error> {
        let claim = task.claim_lapses_at.map(|at| super::TaskClaim {
            lapses_at: wire_time(at),
            lapsed: task.claim_lapsed_at.is_some(),
        });
        Ok(Self::builder()
            .claim(claim)
            .flags(Vec::new())
            .parent(parent)
            .key(format_key(KeyKind::Task, task.number))
            .task_id(Secret::from(encode_task_id(task.random_id)))
            .title(task.title)
            .state(
                TaskState::try_from(task.state.as_str())
                    .map_err(|_| DbErr::Type("Invalid task state".into()))?,
            )
            .group(None)
            .person(person)
            .agent_id(task.agent_id.map(|id| id.to_string()))
            .holder(task.holder.map(|id| id.to_string()))
            .holder_id(task.holder.map(|id| id.to_string()))
            .agent_name(None)
            .planner_agent_name(None)
            .state_changed_agent_name(None)
            .state_reason(task.state_reason)
            .state_changed_by(task.state_changed_by.map(|id| id.to_string()))
            .state_changed_agent_id(task.state_changed_agent_id.map(|id| id.to_string()))
            .state_changed_at(wire_time(task.state_changed_at))
            .planner(task.planner_person_id.map(|id| id.to_string()))
            .planner_agent_id(task.planner_agent_id.map(|id| id.to_string()))
            .created_at(wire_time(task.created_at))
            .result(task.result)
            .result_version(task.result_version)
            .started_at(task.started_at.map(wire_time))
            .ended_at(task.ended_at.map(wire_time))
            .last_activity_at(wire_time(task.last_activity_at))
            .latest_checkpoint(
                task.latest_checkpoint_headline
                    .zip(task.latest_checkpoint_at)
                    .map(|(headline, at)| LatestCheckpoint {
                        headline,
                        at: wire_time(at),
                    }),
            )
            .build())
    }
}

impl TryFrom<(checkpoint::Model, String)> for Checkpoint {
    type Error = DbErr;

    fn try_from((checkpoint, name): (checkpoint::Model, String)) -> Result<Self, Self::Error> {
        let steps = match (checkpoint.steps_done, checkpoint.steps_of) {
            (None, None) => None,
            (Some(done), Some(of)) => Some(
                CheckpointSteps::try_new(done, of)
                    .map_err(|error| DbErr::Type(error.to_string()))?,
            ),
            _ => return Err(DbErr::Type("Incomplete checkpoint steps".into())),
        };
        Ok(Self::builder()
            .id(checkpoint.id.to_string())
            .at(wire_time(checkpoint.created_at))
            .agent(AgentIdentity {
                id: checkpoint.agent_id.to_string(),
                name,
            })
            .headline(checkpoint.headline)
            .body(checkpoint.body)
            .steps(steps)
            .chapter(checkpoint.chapter)
            .build())
    }
}

impl From<SpaceAccessError> for TaskError {
    fn from(error: SpaceAccessError) -> Self {
        Self::Access(error.into())
    }
}

impl TaskError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::Filter(_) | Self::InvalidCursor | Self::InvalidPageSize(_) => {
                "request.invalid_query"
            }
            Self::NoChanges(_) => "request.invalid_body",
            Self::NotFound => "task.not_found",
            Self::InvalidReason => "task.reason_invalid",
            Self::CheckpointNotFound => "checkpoint.not_found",
            Self::ResultChanged => "task.result_changed",
            Self::NotAbandoned(_) => "task.not_abandoned",
            Self::CancelPreview(_) => "validation.failed",
            Self::CheckpointTooLong { .. } | Self::Text { .. } => "validation.failed",
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskSummary {
    pub claim: Option<super::TaskClaim>,
    pub flags: Vec<super::TaskFlag>,
    pub parent: Option<ParentTask>,
    pub holder_id: Option<String>,
    pub agent_name: Option<String>,
    pub planner_agent_name: Option<String>,
    pub key: String,
    pub task_id: Secret<String>,
    pub title: String,
    pub state: TaskState,
    pub group: Option<TaskGroup>,
    pub person: String,
    pub agent_id: Option<String>,
    pub holder: Option<String>,
    pub state_reason: Option<String>,
    pub state_changed_at: i64,
    pub planner: Option<String>,
    pub planner_agent_id: Option<String>,
    pub last_activity_at: i64,
    pub latest_checkpoint: Option<LatestCheckpoint>,
}

impl From<Task> for TaskSummary {
    fn from(task: Task) -> Self {
        Self {
            claim: task.claim,
            flags: task
                .flags
                .into_iter()
                .filter(|flag| flag.kind != "not_started")
                .collect(),
            parent: task.parent,
            agent_name: task.agent_name,
            planner_agent_name: task.planner_agent_name,
            key: task.key,
            task_id: task.task_id,
            title: task.title,
            state: task.state,
            group: task.group,
            person: task.person,
            agent_id: task.agent_id.map(|id| id.to_string()),
            holder_id: task.holder_id,
            holder: task.holder,
            state_reason: task.state_reason,
            state_changed_at: task.state_changed_at,
            planner: task.planner,
            planner_agent_id: task.planner_agent_id.map(|id| id.to_string()),
            last_activity_at: task.last_activity_at,
            latest_checkpoint: task.latest_checkpoint,
        }
    }
}

impl Serialize for NamespaceTaskSummary {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let task = &self.summary;
        let mut row = serializer.serialize_map(None)?;
        row.serialize_entry("space", &self.space)?;
        row.serialize_entry("claim", &task.claim)?;
        row.serialize_entry("flags", &task.flags)?;
        row.serialize_entry("holder_id", &task.holder_id)?;
        row.serialize_entry("agent_name", &task.agent_name)?;
        row.serialize_entry("planner_agent_name", &task.planner_agent_name)?;
        row.serialize_entry("key", &task.key)?;
        row.serialize_entry("task_id", &task.task_id)?;
        row.serialize_entry("parent", &task.parent)?;
        row.serialize_entry("title", &task.title)?;
        row.serialize_entry("state", &task.state)?;
        row.serialize_entry("person", &task.person)?;
        row.serialize_entry("agent_id", &task.agent_id)?;
        row.serialize_entry("holder", &task.holder)?;
        row.serialize_entry("state_reason", &task.state_reason)?;
        row.serialize_entry("planner", &task.planner)?;
        row.serialize_entry("planner_agent_id", &task.planner_agent_id)?;
        row.serialize_entry("last_activity_at", &task.last_activity_at)?;
        row.serialize_entry("latest_checkpoint", &task.latest_checkpoint)?;
        row.end()
    }
}

pub async fn create_task(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    title: TaskTitle,
) -> Result<CreatedTask, TaskError> {
    write
        .begin_operation(caller, WriteOperation::StartTask, CallTarget::Space(space))
        .await??;
    caller.agent()?;
    create_new_task(write, caller, space, title, TaskCreation::Started).await
}

pub async fn plan_task(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    parent: &str,
    title: TaskTitle,
) -> Result<CreatedTask, TaskError> {
    write
        .begin_operation(caller, WriteOperation::CreateTask, CallTarget::Space(space))
        .await??;
    caller.agent()?;
    if decode_task_id(parent).is_none() {
        return Err(TaskError::NotFound);
    }
    let mut parent = check_task(
        write.access(),
        caller,
        TaskCheck {
            task_id: parent,
            path_space: Some(space),
            action: TaskAction::PlanChild,
        },
    )
    .await?;
    super::task_leases::renew(write, caller, &mut parent).await?;
    if parent.state != "working" {
        return Err(super::task_access::display_error(
            write.transaction(),
            &parent,
            TaskAccessError::Waiting {
                requests: String::new(),
            },
        )
        .await?
        .into());
    }
    create_new_task(write, caller, space, title, TaskCreation::Planned(&parent)).await
}

pub async fn add_checkpoint(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewCheckpoint,
) -> Result<CheckpointAdded, TaskError> {
    write
        .begin_operation(caller, WriteOperation::AddCheckpoint, target.into())
        .await??;
    caller.agent()?;
    let mut task = check_task(
        write.access(),
        caller,
        target.check(TaskAction::AppendCheckpoint),
    )
    .await?;
    super::task_leases::renew(write, caller, &mut task).await?;
    let key = format_key(KeyKind::Task, task.number);
    if let Some(body) = &input.body {
        check_checkpoint_body_length(&key, body.as_str())?;
    }
    let transaction = write.transaction();
    let next_count = task
        .checkpoint_count
        .checked_add(1)
        .ok_or_else(|| DbErr::Type("Checkpoint count exhausted".into()))?;
    let chapter = next_count
        .checked_add(1)
        .ok_or_else(|| DbErr::Type("Checkpoint chapters exhausted".into()))?;
    let (input, removed) = clean_checkpoint(input, &key)?;
    let headline = String::from(input.headline);
    let time = checkpoint_time(&task, write.now_millis()?)?;
    let checkpoint = CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .insert(checkpoint::ActiveModel {
            id: Set(primary_key()),
            task_id: Set(task.id),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            headline: Set(headline.clone()),
            body: Set(input.body.map(String::from)),
            steps_done: Set(input.steps.as_ref().map(CheckpointSteps::done)),
            steps_of: Set(input.steps.as_ref().map(CheckpointSteps::of)),
            chapter: Set(chapter),
            created_at: Set(stored_time(time)?),
        })
        .await?;
    let mut added = checkpoint_added(transaction, &task, checkpoint.clone()).await?;
    added.removed = removed;
    let mut refs = object_refs("checkpoint", checkpoint.id, Some(task.space_id));
    refs.outermost = Some(object_ref("task", task.id));
    let mut task = task.into_active_model();
    task.last_activity_at = Set(stored_time(time)?);
    task.latest_checkpoint_headline = Set(Some(headline));
    task.latest_checkpoint_at = Set(Some(stored_time(time)?));
    task.checkpoint_count = Set(next_count);
    let tasks = TaskRepository::builder().connection(transaction).build();
    tasks.update(task).await?;
    write.record(WriteOperation::AddCheckpoint, &caller.tenant_id, vec![refs]);
    Ok(added)
}

pub async fn change_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    changes: TaskChanges,
) -> Result<TaskWrite, TaskError> {
    if changes.state == Some(TaskState::Canceled) {
        return cancel_changes(write, caller, target, changes).await;
    }
    changes.validate()?;
    validate_reason_characters(changes.state_reason.as_deref())?;
    write
        .begin_operation(caller, WriteOperation::ChangeTask, target.into())
        .await??;
    let mut task = check_task(write.access(), caller, target.check(TaskAction::Change)).await?;
    super::task_leases::renew(write, caller, &mut task).await?;
    let handle = write.handle();
    let has_result = changes.result.is_some();
    let (changed, removed) = match changed_task(task.clone(), changes, caller, write.now_millis()?)
    {
        Err(TaskError::Access(error @ TaskAccessError::Waiting { .. })) => {
            return Err(
                super::task_access::display_error(handle.transaction(), &task, error)
                    .await?
                    .into(),
            );
        }
        result => result?,
    };
    if changed == task {
        write.finish_without_record();
        return task_write_response(write, caller, task, removed).await;
    }
    let task = changed;
    if has_result {
        record_result(handle.transaction(), caller, &task).await?;
    }
    let task = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .update(task.into_active_model().reset_all())
        .await?;
    let task = settle_task_requests(write, caller, task, has_result).await?;
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    write.record(WriteOperation::ChangeTask, &caller.tenant_id, vec![refs]);
    task_write_response(write, caller, task, removed).await
}

pub(super) async fn task_write_response(
    write: &Write<'_>,
    caller: &Caller,
    task: task::Model,
    removed: Vec<String>,
) -> Result<TaskWrite, TaskError> {
    Ok(TaskWrite {
        read: full_task(
            &caller.tenant_id,
            write.handle(),
            task,
            None,
            (write.now_millis()?, write.task_timers().claim_lease),
        )
        .await?,
        removed,
    })
}

pub async fn delete_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<(), TaskError> {
    write
        .begin_operation(caller, WriteOperation::DeleteTask, target.into())
        .await??;
    caller.person()?;
    let task = check_task(write.access(), caller, target.check(TaskAction::Delete)).await?;
    let transaction = write.transaction();
    let files = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .delete_task_agent_files(&task.id.to_string())
        .await?;
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .delete(task.id)
        .await?;
    let mut refs = object_refs("task", task.id, Some(task.space_id));
    refs.version = (task.result_version > 0).then_some(task.result_version);
    write.record(WriteOperation::DeleteTask, &caller.tenant_id, vec![refs]);
    for file in files {
        if file.completed_at.is_none() && file.refused_at.is_none() {
            write.settle_store(file.id, None).await?;
        }
        write.record(
            WriteOperation::DeleteTask,
            &caller.tenant_id,
            vec![agent_file_refs(&file)],
        );
        super::agent_file_stores::schedule_deleted_file_purge(
            write.transaction(),
            &file,
            PurgeClass::Hour,
            SystemTime::now(),
        )
        .await
        .map_err(anyhow::Error::from)?;
    }
    Ok(())
}

/// Lists the party's working and waiting tasks across spaces the caller can open.
pub async fn list_namespace_tasks(
    state: &LibraryState,
    caller: &Caller,
    options: PageOptions,
) -> Result<Page<NamespaceTaskSummary>, TaskError> {
    options.validate()?;
    let binding = cursor_binding(
        format!("namespace-tasks:{}", sha256_hex(&caller.tenant_id)),
        1,
        caller,
    );
    let after = namespace_task_position(&options, &binding)?;
    state
        .run_read(caller, LIST_TASKS, CallTarget::None, async |handle| {
            check_active_person(handle, caller).await?;
            let agent_id = if caller.is_agent() {
                Some(require_stored_id(caller.agent()?)?)
            } else {
                None
            };
            let query = NamespaceTaskQuery {
                tenant_id: &caller.tenant_id,
                person_id: caller.person_id(),
                agent_id,
            };
            let spaces = namespace_task_spaces(state, handle, caller, &query).await?;
            let now = state.now_millis()?;
            let mut records = TaskRepository::builder()
                .connection(handle.transaction())
                .snapshot(Some((
                    stored_time(now)?,
                    state.settings().task_timers.claim_lease,
                )))
                .build()
                .list_namespace(&query, &spaces, after.as_ref(), options.page_size + 1)
                .await?;
            let has_more = records.len() as u64 > options.page_size;
            records.truncate(options.page_size as usize);
            let next_cursor = records.last().filter(|_| has_more).map(|row| {
                encode_keyset(
                    &binding,
                    SortKey::Integer(wire_time(row.last_activity_at)),
                    row.id,
                )
            });
            let items = namespace_task_items(handle, caller, records, now).await?;
            Ok(Page { items, next_cursor })
        })
        .await
}

pub async fn list_tasks(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: TaskFilters,
) -> Result<Page<TaskSummary>, TaskError> {
    filters.validate()?;
    options.validate()?;
    let target = CallTarget::Space(space);
    state
        .run_read(caller, LIST_TASKS, target, async |handle| {
            let space_id = listing_space(handle, caller, space, &filters).await?;
            let list = filters.cursor_version(space).map_err(anyhow::Error::from)?;
            let binding = cursor_binding(list, 2, caller);
            let after = task_position(&options, &binding)?;
            let person_id = match filter_person_id(handle, caller, &filters).await? {
                Some(id) => id,
                None => return Ok(Page::builder().items(Vec::new()).next_cursor(None).build()),
            };
            let filter = listing_filter(&filters, person_id.as_deref(), caller)?;
            let now = state.now_millis()?;
            let mut records = TaskRepository::builder()
                .connection(handle.transaction())
                .snapshot(Some((
                    stored_time(now)?,
                    state.settings().task_timers.claim_lease,
                )))
                .build()
                .list(
                    &space_id.to_string(),
                    &filter,
                    after.as_ref(),
                    options.page_size + 1,
                )
                .await?;
            let has_more = records.len() as u64 > options.page_size;
            records.truncate(options.page_size as usize);
            let next_cursor = records.last().filter(|_| has_more).map(|task| {
                let key = format!("{}:{}", wire_time(task.last_activity_at), task.number);
                encode_keyset(&binding, SortKey::Text(key), task.id)
            });
            let items = summaries(handle, caller, records, now).await?;
            Ok(Page { items, next_cursor })
        })
        .await
}

pub async fn read_task(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
    include: Option<TaskInclude>,
) -> Result<TaskRead, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Space(space),
            async |handle| {
                let task = task_in_space(handle, caller, space, key).await?;
                task_with(
                    handle,
                    caller,
                    (task, space),
                    include,
                    (
                        state.now_millis()?,
                        state.settings().task_timers.claim_lease,
                    ),
                )
                .await
            },
        )
        .await
}

/// Reads a task by its ID alone, as `read_task` would; one in no space the caller can read is `NotFound`.
pub async fn read_task_by_id(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    include: Option<TaskInclude>,
) -> Result<TaskRead, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id).await?;
                let space = task.space_id.to_string();
                task_with(
                    handle,
                    caller,
                    (task, &space),
                    include,
                    (
                        state.now_millis()?,
                        state.settings().task_timers.claim_lease,
                    ),
                )
                .await
            },
        )
        .await
}

/// Reads up to one page of task IDs in one space, with each task's first outline page.
/// Preserves input order and asks the Host's `get_task` policy for every task.
/// Membership and data share one read snapshot; no query runs once per task.
pub async fn read_tasks_by_id(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    task_ids: &[&str],
    outline_page_size: u64,
) -> Result<Vec<TaskRead>, TaskError> {
    PageOptions::new(Some(outline_page_size), None)?;
    if task_ids.len() > super::pagination::MAX_PAGE_SIZE as usize {
        return Err(PageSizeError.into());
    }
    let Some(first) = task_ids.first() else {
        return Ok(Vec::new());
    };
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, first),
            async |handle| {
                // All tasks belong to this space page, so check live tenant and both
                // memberships once in the same snapshot used for the bulk data reads.
                let authorized =
                    check_space(OperationAccess::Read(handle), caller, space, READ_ROLES)
                        .await
                        .map_err(unknown_task)?;
                let space = authorized.space.id.to_string();
                let mut ids = task_ids
                    .iter()
                    .filter_map(|id| decode_task_id(id))
                    .collect::<Vec<_>>();
                ids.sort_unstable();
                ids.dedup();
                let now = state.now_millis()?;
                let records = TaskRepository::builder()
                    .connection(handle.transaction())
                    .snapshot(Some((
                        stored_time(now)?,
                        state.settings().task_timers.claim_lease,
                    )))
                    .build()
                    .by_random_ids(&space, &ids)
                    .await?;
                let by_id = records
                    .into_iter()
                    .map(|row| (encode_task_id(row.random_id), row))
                    .collect::<HashMap<_, _>>();
                let ordered =
                    authorized_task_order(state, handle, caller, task_ids, &by_id).await?;
                task_read_pages(handle, caller, (&space, ordered), outline_page_size, now).await
            },
        )
        .await
}

async fn task_read_pages(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (space, records): (&str, Vec<task::Model>),
    page_size: u64,
    now: i64,
) -> Result<Vec<TaskRead>, TaskError> {
    let transaction = handle.transaction();
    let parents = parents_for(handle, &records).await?;
    let mut ids = records.iter().map(|row| row.id).collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    let holding = PersonRequestRepository::builder()
        .connection(transaction)
        .build()
        .effective_holding(&ids, stored_time(now)?.with_timezone(&chrono::Utc))
        .await?;
    let names = names_for(
        &caller.tenant_id,
        handle,
        &records,
        records
            .iter()
            .filter_map(|row| row.state_changed_by.map(|id| id.to_string()))
            .chain(
                holding
                    .iter()
                    .filter_map(|row| row.waits_on.map(|id| id.to_string())),
            ),
    )
    .await?;
    let mut waiting = HashMap::<_, Vec<_>>::new();
    for row in holding {
        if let Some(task) = row.from_task_id {
            waiting.entry(task).or_default().push(row);
        }
    }
    let agents = agent_names(transaction, &[require_stored_id(space)?]).await?;
    let identity = space_identity(transaction, space).await?;
    let checkpoints = first_checkpoint_pages(transaction, &ids, page_size).await?;
    let files = task_page_files(transaction, &caller.tenant_id, &ids, &agents).await?;
    records
        .into_iter()
        .map(|task| {
            let binding = checkpoint_binding(space, task.number, caller);
            let outline = checkpoint_records(
                checkpoints.get(&task.id).cloned().unwrap_or_default(),
                page_size,
                &binding,
                &agents,
            )?;
            let files = files.get(&task.id).cloned().unwrap_or_default();
            let requests = waiting.remove(&task.id).unwrap_or_default();
            let task = named_task(task, &names, now, true, &parents)?;
            let mut read = task_record(task, &names, identity.clone(), Some(outline), files)?;
            read.waiting_requests = waiting_request_records(requests, &names)?;
            Ok(read)
        })
        .collect()
}

/// Returns the checkpoint as a repeat of `add_checkpoint` would.
pub async fn read_checkpoint(
    state: &LibraryState,
    caller: &Caller,
    task_id: &str,
    checkpoint_id: &str,
) -> Result<CheckpointAdded, TaskError> {
    state
        .run_read(
            caller,
            "get_task",
            CallTarget::Object(TargetKind::Task, task_id),
            async |handle| {
                let task = readable_task(handle, caller, task_id).await?;
                let checkpoint = CheckpointRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(&task.id.to_string(), checkpoint_id)
                    .await?
                    .ok_or(TaskError::CheckpointNotFound)?;
                checkpoint_added(handle.transaction(), &task, checkpoint).await
            },
        )
        .await
}

pub async fn read_outline(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
    options: PageOptions,
) -> Result<Page<Checkpoint>, TaskError> {
    state
        .run_read(
            caller,
            "get_task_outline",
            CallTarget::Space(space),
            async |handle| {
                let task = task_in_space(handle, caller, space, key).await?;
                checkpoint_page(handle.transaction(), caller, &task, space, options).await
            },
        )
        .await
}

#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskTarget<'a> {
    pub path_space: Option<&'a str>,
    /// The task's ID, or its key when `path_space` names its space.
    pub task_id: &'a str,
}

impl<'a> TaskTarget<'a> {
    pub(super) fn check(self, action: TaskAction) -> TaskCheck<'a> {
        TaskCheck {
            path_space: self.path_space,
            task_id: self.task_id,
            action,
        }
    }
}

impl<'a> From<TaskTarget<'a>> for CallTarget<'a> {
    fn from(target: TaskTarget<'a>) -> Self {
        target.path_space.map_or(
            CallTarget::Object(TargetKind::Task, target.task_id),
            CallTarget::Space,
        )
    }
}

#[derive(Clone, Copy)]
enum TaskCreation<'a> {
    Planned(&'a task::Model),
    Started,
}

impl<'a> TaskCreation<'a> {
    const fn parent(self) -> Option<&'a task::Model> {
        match self {
            Self::Planned(parent) => Some(parent),
            Self::Started => None,
        }
    }

    fn model(
        self,
        caller: &Caller,
        space_id: Uuid,
        (number, title): (i64, TaskTitle),
        now: i64,
    ) -> Result<task::ActiveModel, TaskError> {
        let planned = self.parent().is_some();
        let agent = if planned {
            None
        } else {
            Some(require_stored_id(caller.agent()?)?)
        };
        let held = (!planned).then(|| caller.holding_session()).flatten();
        let task_id = random_task_id().map_err(anyhow::Error::from)?;
        Ok(task::ActiveModel {
            id: Set(primary_key()),
            space_id: Set(space_id),
            number: Set(number),
            random_id: Set(task_id),
            person_id: Set(require_stored_id(&caller.person_id)?),
            agent_id: Set(agent),
            holder: Set(agent),
            holding_sign_in_id: Set(held.map(|(id, _)| id)),
            holding_session_key: Set(held.map(|(_, key)| key.to_owned())),
            claimed_at: Set((!planned).then_some(stored_time(now)?)),
            claim_lapses_at: Set(None),
            claim_lapsed_at: Set(None),
            lapsed_holder: Set(None),
            quiet: Set(false),
            last_holder_write_at: Set(stored_time(now)?),
            parent_id: Set(self.parent().map(|parent| parent.id)),
            planner_person_id: Set(planned.then_some(require_stored_id(&caller.person_id)?)),
            planner_agent_id: Set(planned.then(|| caller.agent_id()).flatten()),
            state_reason: Set(None),
            state_changed_by: Set(Some(require_stored_id(&caller.person_id)?)),
            state_changed_agent_id: Set(caller.agent_id()),
            state_changed_at: Set(stored_time(now)?),
            latest_checkpoint_headline: Set(None),
            latest_checkpoint_at: Set(None),
            checkpoint_count: Set(0),
            created_at: Set(stored_time(now)?),
            title: Set(title.into()),
            state: Set(if planned { "planned" } else { "working" }.to_owned()),
            result: Set(String::new()),
            result_version: Set(0),
            started_at: Set((!planned).then_some(stored_time(now)?)),
            ended_at: Set(None),
            last_activity_at: Set(stored_time(now)?),
        })
    }

    const fn operation(self) -> WriteOperation {
        match self {
            Self::Planned(_) => WriteOperation::CreateTask,
            Self::Started => WriteOperation::StartTask,
        }
    }
}

async fn create_new_task(
    write: &mut Write<'_>,
    caller: &Caller,
    space: &str,
    title: TaskTitle,
    creation: TaskCreation<'_>,
) -> Result<CreatedTask, TaskError> {
    let authorized = check_space(write.access(), caller, space, WRITE_ROLES).await?;
    let transaction = write.transaction();
    let space_id = authorized.space.id;
    let number = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(&space_id.to_string(), space::Column::NextTaskNumber)
        .await?;
    let mut sanitizer = TextSanitizer::new();
    let mut title = String::from(title);
    sanitizer.clean(
        &mut title,
        &format!("{}'s title", format_key(KeyKind::Task, number)),
    );
    let title = TaskTitle::try_from(title).map_err(|error| TaskError::Text {
        field: "title",
        error,
    })?;
    let mut model = creation.model(caller, space_id, (number, title), write.now_millis()?)?;
    if matches!(creation, TaskCreation::Started) {
        model.claim_lapses_at = Set(Some(stored_time(
            write.now_millis()?
                + i64::try_from(write.task_timers().claim_lease.as_millis())
                    .map_err(anyhow::Error::from)?,
        )?));
    }
    let task = TaskRepository::builder()
        .connection(transaction)
        .build()
        .insert(model)
        .await?;
    write.record(
        creation.operation(),
        &caller.tenant_id,
        vec![object_refs("task", task.id, Some(space_id))],
    );
    let mut created = CreatedTask::from((task, creation.parent().map(ParentTask::from)));
    created.removed = sanitizer.into_removals();
    Ok(created)
}

fn changed_task(
    task: task::Model,
    changes: TaskChanges,
    caller: &Caller,
    now: i64,
) -> Result<(task::Model, Vec<String>), TaskError> {
    let mut task = task;
    check_task_changes(&task, &changes)?;
    let has_reason = changes.state_reason.is_some();
    if let Some(state) = changes.state {
        change_state(&mut task, state, changes.state_reason, caller, now)?;
    } else if changes.state_reason.is_some() {
        return Err(TaskError::InvalidReason);
    }
    let mut sanitizer = TextSanitizer::new();
    let key = format_key(KeyKind::Task, task.number);
    if let Some(title) = changes.title {
        let title: TaskTitle = clean_task_text(
            title.into(),
            &format!("{key}'s title"),
            "title",
            &mut sanitizer,
        )?;
        task.title = title.into();
    }
    if let Some(result) = changes.result {
        let expected = (task.result_version > 0).then_some(task.result_version);
        if changes.result_version != expected {
            return Err(TaskError::ResultChanged);
        }
        task.result_version = task
            .result_version
            .checked_add(1)
            .ok_or_else(|| anyhow::anyhow!("Result version overflow"))?;
        let result: TaskResult = clean_task_text(
            result.into(),
            &format!("{key}'s result"),
            "result",
            &mut sanitizer,
        )?;
        task.result = result.into();
        task.last_activity_at = stored_time(now.max(wire_time(task.last_activity_at)))?;
    }
    if has_reason {
        let reason = match task.state.as_str() {
            "canceled" => "cancel",
            "failed" => "failure",
            _ => "state",
        };
        sanitizer.clean_optional(&mut task.state_reason, &format!("{key}'s {reason} reason"));
        validate_reason_characters(task.state_reason.as_deref()).map_err(|_| TaskError::Text {
            field: "reason",
            error: if task
                .state_reason
                .as_deref()
                .is_some_and(|value| value.trim().is_empty())
            {
                TaskTextError::Empty
            } else {
                TaskTextError::TooLong(TASK_REASON_MAX_CHARACTERS)
            },
        })?;
    }
    Ok((task, sanitizer.into_removals()))
}

pub(super) async fn names_for(
    tenant: &str,
    handle: OperationHandle<'_>,
    tasks: &[task::Model],
    state_changers: impl Iterator<Item = String>,
) -> anyhow::Result<HashMap<String, String>> {
    let mut ids: Vec<String> = tasks
        .iter()
        .flat_map(|task| {
            [
                Some(task.person_id.to_string()),
                task.planner_person_id.map(|id| id.to_string()),
            ]
        })
        .flatten()
        .chain(state_changers)
        .collect();
    ids.sort_unstable();
    ids.dedup();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut names = people_names(handle.transaction(), tenant, &ids).await?;
    let mut spaces = tasks.iter().map(|task| task.space_id).collect::<Vec<_>>();
    spaces.sort_unstable();
    spaces.dedup();
    names.extend(
        agent_names(handle.transaction(), &spaces)
            .await?
            .into_iter()
            .map(|(id, name)| (id.to_string(), name)),
    );
    Ok(names)
}

pub(super) async fn parents_for(
    handle: OperationHandle<'_>,
    tasks: &[task::Model],
) -> Result<HashMap<Uuid, ParentTask>, DbErr> {
    let mut ids = tasks
        .iter()
        .filter_map(|task| task.parent_id)
        .collect::<Vec<_>>();
    ids.sort_unstable();
    ids.dedup();
    Ok(TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|task| (task.id, ParentTask::from(&task)))
        .collect())
}

pub(super) fn named_task(
    task: task::Model,
    names: &HashMap<String, String>,
    now: i64,
    grouped: bool,
    parents: &HashMap<Uuid, ParentTask>,
) -> Result<Task, DbErr> {
    let name = names
        .get(&task.person_id.to_string())
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing task person name".into()))?;
    let planner = task
        .planner_person_id
        .as_ref()
        .map(|id| {
            names
                .get(&id.to_string())
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing planner person name".into()))
        })
        .transpose()?;
    let parent = task
        .parent_id
        .map(|id| {
            parents
                .get(&id)
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing parent task identity".into()))
        })
        .transpose()?;
    let task_flags = super::task_leases::flags(&task, now);
    let quiet = task.quiet && task.state == "working";
    let mut result = Task::try_from((task, name, parent))?;
    result.flags = task_flags;
    if let Some(claim) = result.claim.as_mut() {
        claim.lapsed |= claim.lapses_at <= now;
    }
    result.group = grouped
        .then(|| TaskGroup::of(result.state, result.state_changed_at, now))
        .flatten();
    if quiet && grouped {
        result.group = Some(TaskGroup::FailedOrQuiet);
    }
    result.planner = planner;
    result.agent_name = result
        .agent_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    result.planner_agent_name = result
        .planner_agent_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    result.state_changed_agent_name = result
        .state_changed_agent_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    result.holder = result
        .holder_id
        .as_ref()
        .and_then(|id| names.get(id).cloned());
    Ok(result)
}

pub(super) async fn full_task(
    tenant: &str,
    handle: OperationHandle<'_>,
    task: task::Model,
    checkpoints: Option<Page<Checkpoint>>,
    (now, lease): (i64, Duration),
) -> Result<TaskRead, TaskError> {
    let task = TaskRepository::builder()
        .connection(handle.transaction())
        .snapshot(Some((stored_time(now)?, lease)))
        .build()
        .by_id(&task.id.to_string())
        .await?
        .ok_or(TaskError::NotFound)?;
    let parents = parents_for(handle, from_ref(&task)).await?;
    let holding = PersonRequestRepository::builder()
        .connection(handle.transaction())
        .build()
        .effective_holding(&[task.id], stored_time(now)?.with_timezone(&chrono::Utc))
        .await?;
    let names = names_for(
        tenant,
        handle,
        from_ref(&task),
        task.state_changed_by
            .map(|id| id.to_string())
            .into_iter()
            .chain(
                holding
                    .iter()
                    .filter_map(|row| row.waits_on.map(|id| id.to_string())),
            ),
    )
    .await?;
    let space = space_identity(handle.transaction(), &task.space_id.to_string()).await?;
    let files = completed_agent_files(handle.transaction(), tenant, &task.id.to_string()).await?;
    let task = named_task(task, &names, now, true, &parents)?;
    let mut read = task_record(task, &names, space, checkpoints, files)?;
    read.waiting_requests = waiting_request_records(holding, &names)?;
    Ok(read)
}

fn waiting_request_records(
    rows: Vec<space_person_request::Model>,
    names: &HashMap<String, String>,
) -> Result<Vec<TaskWaitingRequest>, DbErr> {
    rows.into_iter()
        .map(|row| {
            Ok(TaskWaitingRequest {
                id: row.id.to_string(),
                key: format_key(
                    KeyKind::Request,
                    row.number
                        .ok_or_else(|| DbErr::Type("Task request is missing its number".into()))?,
                ),
                kind: row.kind,
                waits_on: row
                    .waits_on
                    .map(|id| {
                        let id = id.to_string();
                        let name = names
                            .get(&id)
                            .cloned()
                            .ok_or_else(|| DbErr::Type("Missing waiting person name".into()))?;
                        Ok::<_, DbErr>(TaskWaitingPerson { id, name })
                    })
                    .transpose()?,
                asked_at: ApiTime(row.created_at.with_timezone(&chrono::Utc)),
            })
        })
        .collect()
}

fn task_record(
    mut task: Task,
    names: &HashMap<String, String>,
    space: SpaceIdentity,
    checkpoints: Option<Page<Checkpoint>>,
    files: Vec<AgentFile>,
) -> Result<TaskRead, TaskError> {
    task.state_changed_by = task
        .state_changed_by
        .map(|id| {
            names
                .get(&id)
                .cloned()
                .ok_or_else(|| DbErr::Type("Missing state changer person name".into()))
        })
        .transpose()?;
    Ok(TaskRead {
        waiting_requests: Vec::new(),
        space,
        task,
        outline: checkpoints,
        files,
        results: None,
    })
}

async fn readable_task(
    handle: OperationHandle<'_>,
    caller: &Caller,
    task_id: &str,
) -> Result<task::Model, TaskError> {
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let task = resolve_task(handle.transaction(), caller, None, task_id)
        .await
        .map_err(unknown_task_access)?
        .ok_or(TaskError::NotFound)?;
    let space = task.space_id.to_string();
    let access = OperationAccess::Read(handle);
    check_space(access, caller, &space, READ_ROLES)
        .await
        .map_err(unknown_task)?;
    Ok(task)
}

pub(super) async fn task_in_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    task: &str,
) -> Result<task::Model, TaskError> {
    let access = OperationAccess::Read(handle);
    let authorized = check_space(access, caller, space, READ_ROLES).await?;
    resolve_task(handle.transaction(), caller, Some(&authorized.space), task)
        .await?
        .filter(|found| found.space_id == authorized.space.id)
        .ok_or(TaskError::NotFound)
}

async fn completed_agent_files(
    transaction: &DatabaseTransaction,
    tenant: &str,
    task_id: &str,
) -> Result<Vec<AgentFile>, DbErr> {
    let rows = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed(task_id)
        .await?;
    let names = agent_names(
        transaction,
        &rows.iter().map(|row| row.space_id).collect::<Vec<_>>(),
    )
    .await?;
    let people = link_person_names(transaction, tenant, &rows).await?;
    rows.into_iter()
        .map(|row| {
            let name = agent_name(&names, row.agent_id)?;
            AgentFile::from_row(row, name, &people)
        })
        .collect()
}

pub(super) async fn listing_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    filters: &TaskFilters,
) -> Result<Uuid, TaskError> {
    let roles = if filters.claimable {
        WRITE_ROLES
    } else {
        READ_ROLES
    };
    let authorized = check_space(OperationAccess::Read(handle), caller, space, roles).await?;
    Ok(authorized.space.id)
}

pub(super) async fn filter_person_id(
    handle: OperationHandle<'_>,
    caller: &Caller,
    filters: &TaskFilters,
) -> Result<Option<Option<String>>, TaskError> {
    let Some(name) = filters.person.as_deref() else {
        return Ok(Some(None));
    };
    let person = person_by_username(handle.transaction(), &caller.tenant_id, name)
        .await
        .map_err(SpaceAccessError::from)?;
    Ok(person.map(|person| Some(person.id)))
}

async fn checkpoint_added(
    transaction: &DatabaseTransaction,
    task: &task::Model,
    checkpoint: checkpoint::Model,
) -> Result<CheckpointAdded, TaskError> {
    let names = agent_names(transaction, from_ref(&task.space_id)).await?;
    let name = agent_name(&names, checkpoint.agent_id)?;
    Ok(CheckpointAdded {
        task_id: Secret::from(encode_task_id(task.random_id)),
        key: format_key(KeyKind::Task, task.number),
        title: task.title.clone(),
        checkpoint: Checkpoint::try_from((checkpoint, name))?,
        removed: Vec::new(),
    })
}

async fn checkpoint_page(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    task: &task::Model,
    space: &str,
    options: PageOptions,
) -> Result<Page<Checkpoint>, TaskError> {
    options.validate()?;
    let binding = checkpoint_binding(space, task.number, caller);
    let after = match decode_keyset(
        &binding,
        options.cursor.as_deref(),
        TaskError::InvalidCursor,
    )? {
        Some(position) => match position.sort_key {
            SortKey::Integer(time) if valid_wire_time(time) => Some(time),
            _ => return Err(TaskError::InvalidCursor),
        },
        None => None,
    };
    let records = CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .list(&task.id.to_string(), after, options.page_size + 1)
        .await?;
    let names = agent_names(transaction, &[task.space_id]).await?;
    checkpoint_records(records, options.page_size, &binding, &names)
}

fn checkpoint_binding(space: &str, number: i64, caller: &Caller) -> CursorBinding {
    cursor_binding(format!("checkpoints:{space}:{number}"), 1, caller)
}

async fn first_checkpoint_pages(
    transaction: &DatabaseTransaction,
    ids: &[Uuid],
    page_size: u64,
) -> Result<HashMap<Uuid, Vec<checkpoint::Model>>, DbErr> {
    let mut checkpoints: HashMap<_, Vec<_>> = HashMap::new();
    for row in CheckpointRepository::builder()
        .connection(transaction)
        .build()
        .first_pages(ids, page_size + 1)
        .await?
    {
        checkpoints.entry(row.task_id).or_default().push(row);
    }
    Ok(checkpoints)
}

fn checkpoint_records(
    mut records: Vec<checkpoint::Model>,
    page_size: u64,
    binding: &CursorBinding,
    names: &HashMap<uuid::Uuid, String>,
) -> Result<Page<Checkpoint>, TaskError> {
    let has_more = records.len() as u64 > page_size;
    records.truncate(page_size as usize);
    let next_cursor = records.last().filter(|_| has_more).map(|checkpoint| {
        encode_keyset(
            binding,
            SortKey::Integer(wire_time(checkpoint.created_at)),
            checkpoint.id,
        )
    });
    Ok(Page::builder()
        .items(
            records
                .into_iter()
                .map(|row| {
                    let name = agent_name(names, row.agent_id)?;
                    Checkpoint::try_from((row, name))
                })
                .collect::<Result<Vec<_>, DbErr>>()?,
        )
        .next_cursor(next_cursor)
        .build())
}

fn task_position(
    options: &PageOptions,
    binding: &CursorBinding,
) -> Result<Option<TaskAfter>, TaskError> {
    let Some(position) =
        decode_keyset(binding, options.cursor.as_deref(), TaskError::InvalidCursor)?
    else {
        return Ok(None);
    };
    let SortKey::Text(value) = position.sort_key else {
        return Err(TaskError::InvalidCursor);
    };
    let (time, number) = value.split_once(':').ok_or(TaskError::InvalidCursor)?;
    let time = time.parse::<i64>().map_err(|_| TaskError::InvalidCursor)?;
    let number = number
        .parse::<i64>()
        .map_err(|_| TaskError::InvalidCursor)?;
    if !valid_wire_time(time) || number <= 0 {
        return Err(TaskError::InvalidCursor);
    }
    Ok(Some(
        TaskAfter::builder()
            .last_activity_at(time)
            .number(number)
            .build(),
    ))
}

pub(super) fn listing_filter<'a>(
    filters: &'a TaskFilters,
    person_id: Option<&'a str>,
    caller: &'a Caller,
) -> Result<TaskListFilter<'a>, TaskError> {
    let own_agent_id = (filters.own && caller.is_agent())
        .then(|| caller.agent())
        .transpose()?;
    Ok(TaskListFilter {
        person_id,
        agent: filters.agent.as_deref(),
        state: filters
            .claimable
            .then_some(TaskState::Planned)
            .or(filters.state)
            .map(TaskState::as_str),
        own_person_id: filters.own.then(|| caller.person_id()),
        own_agent_id,
        keyword: filters.keyword.as_ref().map(TaskKeyword::as_str),
    })
}

async fn task_with(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (task, space): (task::Model, &str),
    include: Option<TaskInclude>,
    (now, lease): (i64, Duration),
) -> Result<TaskRead, TaskError> {
    let checkpoints = match &include {
        Some(TaskInclude::Outline(options)) => Some(
            checkpoint_page(handle.transaction(), caller, &task, space, options.clone()).await?,
        ),
        _ => None,
    };
    let results = match include {
        Some(TaskInclude::Results(options)) => {
            Some(result_page(handle, caller, &task, options).await?)
        }
        _ => None,
    };
    let mut read = full_task(&caller.tenant_id, handle, task, checkpoints, (now, lease)).await?;
    read.results = results;
    Ok(read)
}

// A call by task ID names no space, so a space the caller can't see answers as an unknown task.
fn unknown_task(error: SpaceAccessError) -> TaskError {
    match error {
        SpaceAccessError::NotFound => TaskError::NotFound,
        error => error.into(),
    }
}

// A task of another tenant answers as an unknown task, like an unreadable space.
fn unknown_task_access(error: TaskAccessError) -> TaskError {
    match error {
        TaskAccessError::NotFound => TaskError::NotFound,
        error => error.into(),
    }
}

fn namespace_task_position(
    options: &PageOptions,
    binding: &CursorBinding,
) -> Result<Option<NamespaceTaskAfter>, TaskError> {
    decode_keyset(binding, options.cursor.as_deref(), TaskError::InvalidCursor)?
        .map(|position| match position.sort_key {
            SortKey::Integer(time) if valid_wire_time(time) => Ok(NamespaceTaskAfter {
                last_activity_at: time,
                id: position.id,
            }),
            _ => Err(TaskError::InvalidCursor),
        })
        .transpose()
}

async fn namespace_task_spaces(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    query: &NamespaceTaskQuery<'_>,
) -> Result<Vec<Uuid>, TaskError> {
    let candidates = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .namespace_spaces(query)
        .await?;
    let mut allowed = Vec::new();
    // Host policy accepts one call target at a time.
    for id in candidates {
        if state
            .allow_caller_policy(
                handle.transaction(),
                &CallContext {
                    caller,
                    operation: LIST_TASKS.into(),
                    target: CallTarget::Space(&id.to_string()),
                    person_add: None,
                    new_agent: false,
                },
            )
            .await?
            .is_ok()
        {
            allowed.push(id);
        }
    }
    Ok(allowed)
}

async fn namespace_task_items(
    handle: OperationHandle<'_>,
    caller: &Caller,
    records: Vec<task::Model>,
    now: i64,
) -> Result<Vec<NamespaceTaskSummary>, TaskError> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let mut ids: Vec<_> = records.iter().map(|row| row.space_id).collect();
    ids.sort_unstable();
    ids.dedup();
    let spaces: HashMap<_, _> = SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .current_identities(&ids)
        .await?
        .into_iter()
        .map(|(id, name, slug)| {
            (
                id,
                SpaceIdentity {
                    id: id.to_string(),
                    slug,
                    name,
                },
            )
        })
        .collect();
    let parents = parents_for(handle, &records).await?;
    let names = names_for(&caller.tenant_id, handle, &records, empty()).await?;
    records
        .into_iter()
        .map(|row| {
            let space = spaces
                .get(&row.space_id)
                .cloned()
                .ok_or_else(|| anyhow::anyhow!("Space has no current identity"))?;
            Ok(NamespaceTaskSummary {
                space,
                summary: TaskSummary::from(named_task(row, &names, now, false, &parents)?),
            })
        })
        .collect()
}

fn clean_task_text<T: TryFrom<String, Error = TaskTextError>>(
    mut text: String,
    location: &str,
    field: &'static str,
    sanitizer: &mut TextSanitizer,
) -> Result<T, TaskError> {
    sanitizer.clean(&mut text, location);
    T::try_from(text).map_err(|error| TaskError::Text { field, error })
}

fn clean_checkpoint(
    input: NewCheckpoint,
    key: &str,
) -> Result<(NewCheckpoint, Vec<String>), TaskError> {
    let mut sanitizer = TextSanitizer::new();
    let location = format!("{key}'s checkpoint");
    let input = NewCheckpoint {
        headline: clean_task_text::<CheckpointHeadline>(
            input.headline.into(),
            &location,
            "headline",
            &mut sanitizer,
        )?,
        body: input
            .body
            .map(|body| {
                clean_task_text::<CheckpointBody>(body.into(), &location, "body", &mut sanitizer)
            })
            .transpose()?,
        steps: input.steps,
    };
    if let Some(body) = &input.body {
        check_checkpoint_body_length(key, body.as_str())?;
    }
    Ok((input, sanitizer.into_removals()))
}

fn checkpoint_time(task: &task::Model, now: i64) -> Result<i64, TaskError> {
    let latest = task
        .latest_checkpoint_at
        .unwrap_or(task.last_activity_at)
        .max(task.last_activity_at);
    Ok(now.max(
        wire_time(latest)
            .checked_add(1)
            .ok_or_else(|| DbErr::Type("Checkpoint times exhausted".into()))?,
    ))
}

fn check_checkpoint_body_length(key: &str, body: &str) -> Result<(), TaskError> {
    let actual = body.chars().count();
    if actual > CHECKPOINT_MAX_CHARACTERS {
        return Err(TaskError::CheckpointTooLong {
            key: key.to_owned(),
            actual,
            limit: CHECKPOINT_MAX_CHARACTERS,
        });
    }
    Ok(())
}

fn check_task_changes(task: &task::Model, changes: &TaskChanges) -> Result<(), TaskError> {
    let repeating = changes
        .state
        .is_some_and(|state| state.as_str() == task.state)
        && changes.state_reason.is_none();
    if matches!(task.state.as_str(), "failed" | "canceled")
        && (!repeating || changes.title.is_some() || changes.result.is_some())
    {
        return Err(TaskAccessError::StateInvalid(task.state.clone()).into());
    }
    if task.state == "planned"
        && (changes
            .state
            .is_some_and(|state| !matches!(state, TaskState::Canceled | TaskState::Planned))
            || changes.result.is_some())
    {
        return Err(TaskAccessError::StateInvalid(task.state.clone()).into());
    }
    Ok(())
}

async fn settle_task_requests(
    write: &mut Write<'_>,
    caller: &Caller,
    task: task::Model,
    has_result: bool,
) -> Result<task::Model, TaskError> {
    if has_result {
        super::request_decide::stale_task_requests(write, caller, &task)
            .await
            .map_err(anyhow::Error::from)?;
    }
    if matches!(task.state.as_str(), "done" | "failed" | "canceled") {
        super::request_decide::withdraw_task_requests(
            write,
            (&caller.tenant_id, Some(caller.person_id())),
            &task,
        )
        .await
        .map_err(anyhow::Error::from)?;
    }
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&task.id.to_string())
        .await?
        .ok_or(TaskError::NotFound)
}

async fn task_page_files(
    transaction: &DatabaseTransaction,
    tenant: &str,
    ids: &[Uuid],
    agents: &HashMap<Uuid, String>,
) -> Result<HashMap<Uuid, Vec<AgentFile>>, DbErr> {
    let rows = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed_for_tasks(ids)
        .await?;
    let people = link_person_names(transaction, tenant, &rows).await?;
    let mut files: HashMap<_, Vec<_>> = HashMap::new();
    for row in rows {
        let task = row.task_id;
        let name = agent_name(agents, row.agent_id)?;
        files
            .entry(task)
            .or_default()
            .push(AgentFile::from_row(row, name, &people)?);
    }
    Ok(files)
}

async fn cancel_changes(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    changes: TaskChanges,
) -> Result<TaskWrite, TaskError> {
    if changes.title.is_some() || changes.result.is_some() {
        return Err(TaskAccessError::PermissionRequired.into());
    }
    super::cancel_task(
        write,
        caller,
        target,
        super::CancelTaskInput {
            reason: changes.state_reason.ok_or(TaskError::InvalidReason)?,
            confirm: false,
        },
    )
    .await
}

async fn authorized_task_order(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    task_ids: &[&str],
    by_id: &HashMap<String, task::Model>,
) -> Result<Vec<task::Model>, TaskError> {
    let mut ordered = Vec::new();
    for (index, id) in task_ids.iter().enumerate() {
        if index != 0 {
            state
                .allow_caller_policy(
                    handle.transaction(),
                    &CallContext {
                        caller,
                        operation: CallOperation::Read("get_task"),
                        target: CallTarget::Object(TargetKind::Task, id),
                        person_add: None,
                        new_agent: false,
                    },
                )
                .await??;
        }
        ordered.push(by_id.get(*id).cloned().ok_or(TaskError::NotFound)?);
    }
    Ok(ordered)
}
