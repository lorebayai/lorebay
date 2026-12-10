use lorebay_storage::StorageError;
use sea_orm::{DbErr, IntoActiveModel, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;

use crate::Refs;
use crate::domain::stored::{stored_id, stored_time, wire_time};
use crate::entity::{space, space_agent_file as agent_file, space_task as task};
use crate::operation::OperationAccess;
use crate::operation::{object_ref, object_refs};
use crate::repository::{AgentFileRepository, SpaceRepository, TaskRepository};
use crate::{
    CallTarget, Caller, DownloadPresentation, DownloadRequest, DownloadSpec, LibraryState,
    OperationHandle, TargetKind, TenantError, UploadRequest, UploadSpec, Write, WriteOperation,
    require_live_tenant,
};

use super::id::primary_key;
use super::key::{ItemRef, KeyKind, format_key};
use super::space_access::{READ_ROLES, SpaceAccessError, check_space};
use super::task_access::{TaskAccessError, TaskAction, check_task};
use super::time::now_millis;
use super::{CallerError, NewAgentFile, TaskTarget};

#[derive(Debug, Error)]
#[non_exhaustive]
pub enum AgentFileError {
    #[error(transparent)]
    Access(#[from] TaskAccessError),
    #[error(transparent)]
    Caller(#[from] CallerError),
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error("The file exceeds the store size limit")]
    FileTooLarge,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("The file is larger than its declared size")]
    LargerThanDeclared,
    #[error("File not found")]
    NotFound,
    #[error("The file content has not been uploaded")]
    NotUploaded,
    #[error("The unfinished part has different bytes")]
    PartChanged { received: u64 },
    #[error("A part before the last must contain whole frames and be at least 5 MiB")]
    PartMisaligned,
    #[error("The part exceeds the size limit")]
    PartTooLarge,
    #[error("The file registration was refused; register a new file")]
    Refused,
    #[error("The reported size is below the received bytes")]
    SentBelowReceived { received: u64 },
    #[error(transparent)]
    Storage(StorageError),
    #[error("The store has ended")]
    StoreEnded,
    #[error("The store is incomplete")]
    StoreIncomplete { received: u64 },
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("The file content exceeds the size limit")]
    TooLarge,
    #[error("The file version was deleted")]
    VersionDeleted,
}

#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum AgentFileCompletion {
    Completed(AgentFileCompleted),
    Refused,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFile {
    pub id: String,
    pub key: String,
    pub agent_name: String,
    pub file_name: String,
    pub summary: String,
    pub size: i64,
    #[serde(skip_serializing)]
    pub scanned: bool,
    pub created_at: i64,
    pub completed_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileCompleted {
    #[serde(flatten)]
    pub agent_file: AgentFile,
    pub task_title: String,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileRegistered {
    pub id: String,
    pub key: String,
    #[serde(flatten)]
    pub upload: UploadRequest,
    pub task_title: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(builder_method(vis = "pub(crate)"), field_defaults(setter(into)))]
pub struct AgentFileRegistration {
    id: String,
    key: String,
    location: String,
    task_title: String,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(builder_method(vis = "pub(crate)"), field_defaults(setter(into)))]
pub struct PreparedAgentFileCompletion {
    agent_file_id: String,
    key: String,
    size: Option<u64>,
    time: i64,
}

impl AgentFileRegistration {
    /// Issues the upload URL after the registration's write has committed.
    pub async fn issue_upload(
        self,
        state: &LibraryState,
    ) -> Result<AgentFileRegistered, AgentFileError> {
        let upload = state
            .storage
            .upload_url(UploadSpec {
                location: &self.location,
                lifetime: state.settings().upload_url_lifetime,
            })
            .await?;
        Ok(AgentFileRegistered {
            id: self.id,
            key: self.key,
            upload,
            task_title: self.task_title,
        })
    }
}

impl AgentFileCompletion {
    /// Converts a committed refusal into the caller's size-limit error.
    pub fn into_result(self) -> Result<AgentFileCompleted, AgentFileError> {
        match self {
            Self::Completed(agent_file) => Ok(agent_file),
            Self::Refused => Err(AgentFileError::TooLarge),
        }
    }
}

impl TryFrom<agent_file::Model> for AgentFile {
    type Error = DbErr;

    fn try_from(model: agent_file::Model) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(model.id.to_string())
            .key(format_key(KeyKind::File, model.number))
            .agent_name(model.agent_name)
            .file_name(model.file_name)
            .summary(model.summary)
            .scanned(model.scanned)
            .size(
                model
                    .size
                    .ok_or_else(|| DbErr::Type("Incomplete file size".into()))?,
            )
            .created_at(wire_time(model.created_at))
            .completed_at(wire_time(
                model
                    .completed_at
                    .ok_or_else(|| DbErr::Type("Incomplete file time".into()))?,
            ))
            .build())
    }
}

impl From<SpaceAccessError> for AgentFileError {
    fn from(error: SpaceAccessError) -> Self {
        Self::Access(error.into())
    }
}

impl From<StorageError> for AgentFileError {
    fn from(error: StorageError) -> Self {
        match error {
            StorageError::ScopeErased(_) => Self::VersionDeleted,
            error => Self::Storage(error),
        }
    }
}

impl AgentFileError {
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::FileTooLarge => "file.too_large",
            Self::LargerThanDeclared => "file.larger_than_declared",
            Self::PartChanged { .. } => "file.part_changed",
            Self::PartMisaligned => "file.part_misaligned",
            Self::PartTooLarge => "validation.payload_too_large",
            Self::SentBelowReceived { .. } => "validation.failed",
            Self::Storage(StorageError::KeysUnavailable { .. }) => "storage.keys_unavailable",
            Self::Storage(_) => "server.internal",
            Self::StoreEnded => "file.store_ended",
            Self::StoreIncomplete { .. } => "file.store_incomplete",
            Self::VersionDeleted => "file.version_deleted",
            Self::NotFound => "agent_file.not_found",
            Self::NotUploaded => "agent_file.not_uploaded",
            Self::Refused => "agent_file.refused",
            Self::Tenant(error) => error.code(),
            Self::TooLarge => "agent_file.too_large",
        }
    }
}

pub async fn check_agent_file_download(
    state: &LibraryState,
    location: &str,
) -> Result<DownloadPresentation, AgentFileError> {
    let file_name = state
        .run_server_read(async |handle| {
            let file = AgentFileRepository::builder()
                .connection(handle.transaction())
                .build()
                .completed_by_storage_key(location)
                .await?
                .ok_or(AgentFileError::NotFound)?;
            require_live_owner(handle, &file).await?;
            Ok::<_, AgentFileError>(file.file_name)
        })
        .await?;
    Ok(presentation(state, file_name))
}

/// Requires a live tenant for registered locations; unregistered locations remain allowed.
pub async fn check_agent_file_upload(
    state: &LibraryState,
    location: &str,
) -> Result<(), AgentFileError> {
    state
        .run_server_read(async |handle| {
            if let Some(file) = AgentFileRepository::builder()
                .connection(handle.transaction())
                .build()
                .by_storage_key(location)
                .await?
            {
                require_live_owner(handle, &file).await?;
            }
            Ok(())
        })
        .await
}

pub async fn get_agent_file_download_url(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    key: &str,
) -> Result<DownloadRequest, AgentFileError> {
    let agent_file = state
        .run_read(
            caller,
            "get_file_url",
            CallTarget::Space(space),
            async |handle| {
                let item = ItemRef::parse(KeyKind::File, key);
                completed_file(handle, caller, space, item).await
            },
        )
        .await?;
    signed_download(state, agent_file).await
}

// TODO(#350): replace with a content stream when URL-based storage goes.
/// Signs a download of a completed file by its ID alone, as `get_agent_file_download_url` would; one in no space the caller can read is `NotFound`.
pub async fn get_agent_file_download_url_by_id(
    state: &LibraryState,
    caller: &Caller,
    file_id: &str,
) -> Result<DownloadRequest, AgentFileError> {
    let agent_file = state
        .run_read(
            caller,
            "get_file_url",
            CallTarget::Object(TargetKind::File, file_id),
            async |handle| {
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let space = AgentFileRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .space_of(&caller.tenant_id, file_id)
                    .await?
                    .ok_or(AgentFileError::NotFound)?;
                completed_file(handle, caller, &space.to_string(), ItemRef::Id(file_id))
                    .await
                    .map_err(unknown_file)
            },
        )
        .await?;
    signed_download(state, agent_file).await
}

pub async fn register_agent_file(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewAgentFile,
) -> Result<AgentFileRegistration, AgentFileError> {
    write
        .begin_operation(caller, WriteOperation::RegisterAgentFile, target.into())
        .await??;
    caller.agent()?;
    let (file, task_title) = insert_registration(write, caller, target, input, None).await?;
    Ok(AgentFileRegistration::builder()
        .id(file.id.to_string())
        .key(format_key(KeyKind::File, file.number))
        .location(file.storage_key)
        .task_title(task_title)
        .build())
}

/// Reads the file size before opening the completion's write transaction.
pub async fn prepare_agent_file_completion(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    key: &str,
) -> Result<PreparedAgentFileCompletion, AgentFileError> {
    let (_, agent_file) = state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            target.into(),
            async |handle| {
                caller.agent()?;
                checked_agent_file(OperationAccess::Read(handle), caller, target, key).await
            },
        )
        .await?;
    if agent_file.refused_at.is_some() {
        return Err(AgentFileError::Refused);
    }
    let size = if agent_file.completed_at.is_some() {
        None
    } else {
        Some(stored_size(state, &agent_file.storage_key).await?)
    };
    Ok(PreparedAgentFileCompletion::builder()
        .agent_file_id(agent_file.id)
        .key(key)
        .size(size)
        .time(now_millis()?)
        .build())
}

pub async fn delete_agent_file(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    key: &str,
) -> Result<(), AgentFileError> {
    write
        .begin_operation(caller, WriteOperation::DeleteAgentFile, target.into())
        .await??;
    caller.person()?;
    let task = check_task(
        write.access(),
        caller,
        target.check(TaskAction::DeleteAgentFile),
    )
    .await?;
    let file = AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_completed(&task.id.to_string(), ItemRef::parse(KeyKind::File, key))
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let refs = agent_file_refs(&file);
    write.delete.push(file.storage_key);
    write.record(
        WriteOperation::DeleteAgentFile,
        &caller.tenant_id,
        vec![refs],
    );
    Ok(())
}

pub async fn complete_agent_file(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    completion: PreparedAgentFileCompletion,
) -> Result<AgentFileCompletion, AgentFileError> {
    write
        .begin_operation(caller, WriteOperation::CompleteAgentFile, target.into())
        .await??;
    caller.agent()?;
    let (task, current) =
        checked_agent_file(write.access(), caller, target, &completion.key).await?;
    if Some(current.id) != stored_id(&completion.agent_file_id) {
        return Err(AgentFileError::NotFound);
    }
    if current.refused_at.is_some() {
        return Err(AgentFileError::Refused);
    }
    if current.completed_at.is_some() {
        let result = completed(current, task.title)?;
        write.finish_without_record();
        return Ok(AgentFileCompletion::Completed(result));
    }
    let size = completion.size.ok_or(AgentFileError::NotUploaded)?;
    if size > write.state().settings().upload_size_limit {
        return refuse_completion(write, &caller.tenant_id, current, completion.time).await;
    }
    let size = i64::try_from(size).map_err(anyhow::Error::from)?;
    let time = completion.time.max(wire_time(task.last_activity_at));
    let transaction = write.transaction();
    let mut current = current.into_active_model();
    current.size = Set(Some(size));
    current.completed_at = Set(Some(stored_time(time)?));
    let current = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .update(current)
        .await?;
    let title = record_file_work(write, task, time).await?;
    let refs = agent_file_refs(&current);
    let result = completed(current, title)?;
    write.record(
        WriteOperation::CompleteAgentFile,
        &caller.tenant_id,
        vec![refs],
    );
    Ok(AgentFileCompletion::Completed(result))
}

pub(super) async fn record_file_work(
    write: &Write<'_>,
    task: task::Model,
    time: i64,
) -> Result<String, AgentFileError> {
    let title = task.title.clone();
    let mut task = task.into_active_model();
    task.work_recorded = Set(1);
    task.last_activity_at = Set(stored_time(time)?);
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .update(task)
        .await?;
    Ok(title)
}

pub(super) async fn insert_registration(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewAgentFile,
    store: Option<agent_file::ActiveModel>,
) -> Result<(agent_file::Model, String), AgentFileError> {
    let task = check_task(
        write.access(),
        caller,
        target.check(TaskAction::RegisterAgentFile),
    )
    .await?;
    let transaction = write.transaction();
    let title = task.title.clone();
    let space_id = task.space_id;
    let task_id = task.id;
    let mut model = task.into_active_model();
    model.work_recorded = Set(1);
    TaskRepository::builder()
        .connection(transaction)
        .build()
        .update(model)
        .await?;
    let number = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(&space_id.to_string(), space::Column::NextAgentFileNumber)
        .await?;
    let store = store.unwrap_or_default();
    let file = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .insert(agent_file::ActiveModel {
            id: if store.id.is_set() {
                store.id
            } else {
                Set(primary_key())
            },
            space_id: Set(space_id),
            task_id: Set(task_id),
            agent_name: Set(caller.agent()?.to_owned()),
            number: Set(number),
            file_name: Set(input.file_name.into()),
            summary: Set(input.summary.into()),
            storage_key: if store.storage_key.is_set() {
                store.storage_key
            } else {
                Set(primary_key().to_string())
            },
            size: Set(None),
            created_at: Set(stored_time(now_millis()?)?),
            completed_at: Set(None),
            refused_at: Set(None),
            scanned: Set(false),
            ..store
        })
        .await?;
    write.record(
        WriteOperation::RegisterAgentFile,
        &caller.tenant_id,
        vec![agent_file_refs(&file)],
    );
    Ok((file, title))
}

async fn refuse_completion(
    write: &mut Write<'_>,
    tenant: &str,
    current: agent_file::Model,
    time: i64,
) -> Result<AgentFileCompletion, AgentFileError> {
    let refs = agent_file_refs(&current);
    let location = current.storage_key.clone();
    let mut current = current.into_active_model();
    current.refused_at = Set(Some(stored_time(time)?));
    AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .update(current)
        .await?;
    write.delete.push(location);
    write.record(WriteOperation::RefuseAgentFile, tenant, vec![refs]);
    Ok(AgentFileCompletion::Refused)
}

async fn stored_size(state: &LibraryState, location: &str) -> Result<u64, AgentFileError> {
    state
        .storage
        .size(location)
        .await?
        .ok_or(AgentFileError::NotUploaded)
}

pub(super) async fn checked_agent_file(
    access: OperationAccess<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    key: &str,
) -> Result<(task::Model, agent_file::Model), AgentFileError> {
    let handle = access.handle();
    let task = check_task(access, caller, target.check(TaskAction::CompleteAgentFile)).await?;
    let agent_file = AgentFileRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_item(
            &task.id.to_string(),
            ItemRef::parse(KeyKind::File, key),
            matches!(handle, OperationHandle::Write(_)),
        )
        .await?
        .ok_or(AgentFileError::NotFound)?;
    Ok((task, agent_file))
}

pub(super) fn completed(
    agent_file: agent_file::Model,
    task_title: String,
) -> Result<AgentFileCompleted, AgentFileError> {
    Ok(AgentFileCompleted {
        agent_file: AgentFile::try_from(agent_file)?,
        task_title,
    })
}

fn presentation(state: &LibraryState, file_name: String) -> DownloadPresentation {
    DownloadPresentation::from_name(file_name, &state.settings().inline_content_types)
}

pub(super) fn agent_file_refs(file: &agent_file::Model) -> Refs {
    let mut refs = object_refs("file", file.id, Some(file.space_id));
    refs.outermost = Some(object_ref("task", file.task_id));
    refs
}

async fn require_live_owner(
    handle: OperationHandle<'_>,
    file: &agent_file::Model,
) -> Result<(), AgentFileError> {
    let space = SpaceRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&file.space_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    Ok(require_live_tenant(handle.transaction(), &space.tenant_id.to_string()).await?)
}

pub(super) async fn completed_file(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
) -> Result<agent_file::Model, AgentFileError> {
    let access = OperationAccess::Read(handle);
    let space = check_space(access, caller, space, READ_ROLES).await?;
    AgentFileRepository::builder()
        .connection(handle.transaction())
        .build()
        .completed_in_space(&space.space.id.to_string(), item)
        .await?
        .ok_or(AgentFileError::NotFound)
}

async fn signed_download(
    state: &LibraryState,
    agent_file: agent_file::Model,
) -> Result<DownloadRequest, AgentFileError> {
    Ok(state
        .storage
        .download_url(DownloadSpec {
            location: &agent_file.storage_key,
            lifetime: state.settings().download_url_lifetime,
            presentation: presentation(state, agent_file.file_name),
        })
        .await?)
}

// A call by file ID names no space, so a space the caller can't see answers as an unknown file.
fn unknown_file(error: AgentFileError) -> AgentFileError {
    match error {
        AgentFileError::Access(TaskAccessError::Space(SpaceAccessError::NotFound)) => {
            AgentFileError::NotFound
        }
        error => error,
    }
}
