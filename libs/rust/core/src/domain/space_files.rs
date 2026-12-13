use std::collections::HashMap;

use lorebay_types::{CursorBinding, SortKey, sha256_hex};
use serde::Serialize;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_names::{agent_name, agent_names};
use super::id::{decode_task_id, encode_task_id};
use super::key::{ItemRef, KeyKind, format_key};
use super::pagination::{cursor_binding, decode_keyset, encode_keyset};
use super::space_access::{READ_ROLES, check_space};
use super::spaces::space_identity;
use crate::domain::stored::{valid_wire_time, wire_time};
use crate::entity::{space_agent_file, space_task};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileRepository, SpaceFileAfter, SpaceFileListRequest, TaskRepository,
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
    #[serde(flatten)]
    pub file: AgentFile,
    pub name: String,
    pub title: String,
    pub kind: String,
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
                let identity =
                    space_identity(handle.transaction(), &file.space_id.to_string()).await?;
                let task = TaskRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(&file.task_id.to_string())
                    .await?
                    .ok_or(AgentFileError::NotFound)?;
                Ok(AgentFileDetail {
                    file: file_summary(
                        file,
                        &task,
                        &agent_names(handle.transaction(), &[task.space_id]).await?,
                    )?,
                    space: identity,
                    task: Some(task.into()),
                    attached_to: None,
                })
            },
        )
        .await
}

fn file_summary(
    file: space_agent_file::Model,
    task: &space_task::Model,
    names: &HashMap<Uuid, String>,
) -> Result<SpaceFileSummary, AgentFileError> {
    Ok(SpaceFileSummary {
        name: format!(
            "{}/{}",
            format_key(KeyKind::Task, task.number),
            file.file_name
        ),
        title: file.file_name.clone(),
        kind: classify_file_kind(&file.file_name).to_owned(),
        file: (file.clone(), agent_name(names, file.agent_id)?).try_into()?,
    })
}

fn classify_file_kind(file_name: &str) -> &'static str {
    let extension = file_name
        .rsplit_once('.')
        .map(|(_, ext)| ext.to_ascii_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "ico" | "tif" | "tiff" | "avif"
        | "heic" => "image",
        "svg" => "svg",
        "pdf" => "pdf",
        "md" | "markdown" | "mdx" => "markdown",
        "txt" | "log" => "plain_text",
        "csv" => "csv",
        "json" => "json",
        "doc" | "docx" | "odt" | "rtf" => "document",
        "ppt" | "pptx" | "odp" | "key" => "slides",
        "xls" | "xlsx" | "ods" | "tsv" => "spreadsheet",
        "mp4" | "mov" | "webm" | "mkv" | "avi" => "video",
        "mp3" | "wav" | "ogg" | "m4a" | "flac" | "aac" => "audio",
        "html" | "htm" => "page",
        "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" => "archive",
        "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "go" | "java" | "kt" | "c" | "cpp" | "h"
        | "hpp" | "cs" | "rb" | "php" | "sh" | "bash" | "zsh" | "sql" | "yaml" | "yml" | "toml"
        | "xml" | "css" | "scss" => "code",
        _ => "other",
    }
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
    let mut items = Vec::with_capacity(tasks.len());
    for (id, _) in tasks {
        let task = task_rows.get(&id).ok_or(AgentFileError::NotFound)?;
        items.push(TaskFileGroup {
            task: task.clone().into(),
            files: files
                .iter()
                .filter(|file| file.task_id == id)
                .map(|file| file_summary(file.clone(), task, &names))
                .collect::<Result<_, _>>()?,
        });
    }
    Ok(Page { items, next_cursor })
}
