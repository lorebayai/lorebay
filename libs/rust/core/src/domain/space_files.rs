use std::collections::HashMap;
use std::slice::from_ref;

use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use sea_orm::{DatabaseTransaction, DbErr};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_files::link_person_names;
use super::agent_names::{agent_name, agent_names};
use super::file_scan::classify_file_kind;
use super::id::{decode_task_id, encode_task_id};
use super::key::{ItemRef, KeyKind, format_key};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::space_access::{READ_ROLES, check_space};
use super::spaces::space_identity;
use crate::domain::stored::{valid_wire_time, wire_time};
use crate::entity::{space_agent_file, space_task};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileRepository, SpaceFileAfter, SpaceFileListRequest, TaskFileAfter, TaskRepository,
};
use crate::{
    AgentFile, AgentFileError, CallTarget, Caller, LibraryState, OperationHandle, Page,
    PageOptions, SpaceIdentity,
};

#[derive(Clone, Debug, Default, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceFileFilters {
    pub name: Option<String>,
    pub task: Option<String>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileTaskIdentity {
    pub task_id: String,
    pub key: String,
    pub title: String,
}

impl From<space_task::Model> for FileTaskIdentity {
    fn from(task: space_task::Model) -> Self {
        Self {
            task_id: encode_task_id(task.random_id),
            key: format_key(KeyKind::Task, task.number),
            title: task.title,
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct SpaceFileSummary {
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<SpaceIdentity>,
    #[serde(flatten)]
    pub file: AgentFile,
    pub name: String,
    pub title: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TaskFileGroup {
    pub task: FileTaskIdentity,
    pub files: Vec<SpaceFileSummary>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileDetail {
    #[serde(flatten)]
    pub file: SpaceFileSummary,
    pub space: SpaceIdentity,
    pub task: Option<FileTaskIdentity>,
    pub attached_to: Option<serde_json::Value>,
}

pub async fn list_space_files(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    options: PageOptions,
    filters: SpaceFileFilters,
) -> Result<Page<TaskFileGroup>, AgentFileError> {
    options.validate()?;
    if let Some(name) = &filters.name {
        let (task, name) = name
            .split_once('/')
            .ok_or(AgentFileError::InvalidFilter("name"))?;
        if !matches!(ItemRef::parse(KeyKind::Task, task), ItemRef::Key(_))
            || name.is_empty()
            || name.contains('\0')
        {
            return Err(AgentFileError::InvalidFilter("name"));
        }
    }
    if let Some(task) = &filters.task {
        let valid = match ItemRef::parse(KeyKind::Task, task) {
            ItemRef::Key(_) => true,
            ItemRef::Id(id) => decode_task_id(id).is_some(),
        };
        if !valid {
            return Err(AgentFileError::InvalidFilter("task"));
        }
    }
    let scope = serde_json::to_string(&(&caller.tenant_id, space, &filters))
        .map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("space-files:{}", sha256_hex(&scope)), 1, caller);
    let after = space_file_after(&binding, options.cursor.as_deref())?;
    state
        .run_read(
            caller,
            "list_files",
            CallTarget::Space(space),
            async |handle| {
                list_file_page(
                    handle,
                    caller,
                    space,
                    FileRead {
                        options: &options,
                        filters: &filters,
                        after,
                        binding: &binding,
                    },
                )
                .await
            },
        )
        .await
}

pub async fn list_task_files(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    task_id: &str,
    options: PageOptions,
) -> Result<Page<SpaceFileSummary>, AgentFileError> {
    options.validate()?;
    let scope =
        serde_json::to_string(&(&caller.tenant_id, space, task_id)).map_err(anyhow::Error::from)?;
    let binding = cursor_binding(format!("task-files:{}", sha256_hex(&scope)), 1, caller);
    let after = task_file_after(&binding, options.cursor.as_deref())?;
    state
        .run_read(
            caller,
            "list_files",
            CallTarget::Space(space),
            async |handle| {
                list_task_file_page(
                    handle,
                    caller,
                    space,
                    task_id,
                    TaskFileRead {
                        options: &options,
                        after,
                        binding: &binding,
                    },
                )
                .await
            },
        )
        .await
}

pub async fn read_space_file(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    file: &str,
) -> Result<AgentFileDetail, AgentFileError> {
    state
        .run_read(
            caller,
            "get_file",
            CallTarget::Space(space),
            async |handle| {
                let file = super::agent_files::completed_file(
                    handle,
                    caller,
                    space,
                    ItemRef::parse(KeyKind::File, file),
                )
                .await?;
                file_detail(handle.transaction(), &caller.tenant_id, file).await
            },
        )
        .await
}

pub(super) async fn file_detail(
    tx: &DatabaseTransaction,
    tenant_id: &str,
    file: space_agent_file::Model,
) -> Result<AgentFileDetail, AgentFileError> {
    let identity = space_identity(tx, &file.space_id.to_string()).await?;
    let task = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_id(&file.task_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let people = link_person_names(tx, tenant_id, from_ref(&file)).await?;
    Ok(AgentFileDetail {
        file: file_summary(
            file,
            task.number,
            &agent_names(tx, &[task.space_id]).await?,
            &people,
        )?,
        space: identity,
        task: Some(task.into()),
        attached_to: None,
    })
}

pub(super) const CURRENT_FILE_VERSION: u64 = 1;

pub(super) fn file_summary(
    file: space_agent_file::Model,
    task_number: i64,
    names: &HashMap<Uuid, String>,
    people: &HashMap<String, String>,
) -> Result<SpaceFileSummary, AgentFileError> {
    let task_key = format_key(KeyKind::Task, task_number);
    let (title, kind, version) = if let Some(address) = file.link_address.as_deref() {
        let title = file.link_title.as_deref().unwrap_or(address).to_owned();
        (title, "link".to_owned(), None)
    } else {
        let file_name = file
            .file_name
            .as_deref()
            .ok_or_else(|| DbErr::Type("Missing file name".into()))?;
        (
            file_name.to_owned(),
            classify_file_kind(file_name).to_owned(),
            Some(CURRENT_FILE_VERSION),
        )
    };
    let name = format!("{task_key}/{title}");
    let agent = agent_name(names, file.agent_id)?;
    Ok(SpaceFileSummary {
        space: None,
        name,
        title,
        kind,
        version,
        file: AgentFile::from_row(file, agent, people)?,
    })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct TaskFileRead<'a> {
    options: &'a PageOptions,
    after: Option<TaskFileAfter>,
    binding: &'a CursorBinding,
}

fn task_file_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<TaskFileAfter>, AgentFileError> {
    let Some(position) = decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? else {
        return Ok(None);
    };
    let SortKey::Text(key) = position.sort_key else {
        return Err(AgentFileError::InvalidCursor);
    };
    let (rank, number) = key.split_once(':').ok_or(AgentFileError::InvalidCursor)?;
    let Ok(rank) = rank.parse::<i32>() else {
        return Err(AgentFileError::InvalidCursor);
    };
    let Ok(number) = number.parse::<i64>() else {
        return Err(AgentFileError::InvalidCursor);
    };
    if !(0..=2).contains(&rank) || number < 1 {
        return Err(AgentFileError::InvalidCursor);
    }
    Ok(Some(TaskFileAfter { rank, number }))
}

fn task_file_rank(file: &space_agent_file::Model) -> i32 {
    if file.link_address.is_some() {
        2
    } else if file.role.as_deref() == Some("requested") {
        0
    } else {
        1
    }
}

async fn list_task_file_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    task_id: &str,
    read: TaskFileRead<'_>,
) -> Result<Page<SpaceFileSummary>, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    if decode_task_id(task_id).is_none() {
        return Err(AgentFileError::NotFound);
    }
    let task = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_random_id(task_id)
        .await?
        .filter(|task| task.space_id == authorized.space.id)
        .ok_or(AgentFileError::NotFound)?;
    let identity = authorized.identity(handle.transaction()).await?;
    let space = authorized.space.id.to_string();
    let mut files = AgentFileRepository::builder()
        .connection(handle.transaction())
        .build()
        .completed_page_for_task(&space, task.id, read.after, read.options.page_size + 1)
        .await?;
    let more = files.len() > read.options.page_size as usize;
    files.truncate(read.options.page_size as usize);
    let next_cursor = files.last().filter(|_| more).map(|file| {
        encode_keyset(
            read.binding,
            SortKey::Text(format!("{}:{}", task_file_rank(file), file.number)),
            file.id,
        )
    });
    let names = agent_names(handle.transaction(), &[authorized.space.id]).await?;
    let people = link_person_names(handle.transaction(), &caller.tenant_id, &files).await?;
    let items = files
        .into_iter()
        .map(|file| {
            file_summary(file, task.number, &names, &people).map(|mut summary| {
                summary.space = Some(identity.clone());
                summary
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Page { items, next_cursor })
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FileRead<'a> {
    options: &'a PageOptions,
    filters: &'a SpaceFileFilters,
    after: Option<SpaceFileAfter>,
    binding: &'a CursorBinding,
}

fn space_file_after(
    binding: &CursorBinding,
    cursor: Option<&str>,
) -> Result<Option<SpaceFileAfter>, AgentFileError> {
    let Some(position) = decode_keyset(binding, cursor, AgentFileError::InvalidCursor)? else {
        return Ok(None);
    };
    match position.sort_key {
        SortKey::Integer(completed_at) if valid_wire_time(completed_at) => {
            Ok(Some(SpaceFileAfter {
                task: position.id,
                completed_at,
            }))
        }
        _ => Err(AgentFileError::InvalidCursor),
    }
}

async fn list_file_page(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    read: FileRead<'_>,
) -> Result<Page<TaskFileGroup>, AgentFileError> {
    let authorized = check_space(OperationAccess::Read(handle), caller, space, READ_ROLES).await?;
    let identity = authorized.identity(handle.transaction()).await?;
    let space = authorized.space.id.to_string();
    let repository = AgentFileRepository::builder()
        .connection(handle.transaction())
        .build();
    let mut tasks = repository
        .space_file_tasks(SpaceFileListRequest {
            space: &space,
            filters: read.filters,
            after: read.after,
            limit: read.options.page_size + 1,
        })
        .await?;
    let more = tasks.len() > read.options.page_size as usize;
    tasks.truncate(read.options.page_size as usize);
    let next_cursor = tasks
        .last()
        .filter(|_| more)
        .map(|(id, at)| encode_keyset(read.binding, SortKey::Integer(wire_time(*at)), *id));
    let ids = tasks.iter().map(|(id, _)| *id).collect::<Vec<_>>();
    let files = repository
        .files_in_tasks(&space, read.filters, &ids)
        .await?;
    let task_rows: HashMap<Uuid, space_task::Model> = TaskRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_ids(&ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    let names = agent_names(handle.transaction(), &[authorized.space.id]).await?;
    let people = link_person_names(handle.transaction(), &caller.tenant_id, &files).await?;
    let mut items = Vec::with_capacity(tasks.len());
    for (id, _) in tasks {
        let task = task_rows.get(&id).ok_or(AgentFileError::NotFound)?;
        items.push(TaskFileGroup {
            task: task.clone().into(),
            files: files
                .iter()
                .filter(|file| file.task_id == id)
                .map(|file| {
                    file_summary(file.clone(), task.number, &names, &people).map(|mut summary| {
                        summary.space = Some(identity.clone());
                        summary
                    })
                })
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(Page { items, next_cursor })
}
