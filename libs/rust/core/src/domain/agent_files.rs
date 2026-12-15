use std::collections::BTreeMap;
use std::time::{Duration, SystemTime};

use lorebay_storage::{PurgeClass, Scope, ScopeKind, StorageError, record_bytes};
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_stores::version_location;
use super::agent_names::{agent_name, agent_names};
use super::key::{ItemRef, KeyKind, format_key};
use super::space_access::{READ_ROLES, SpaceAccessError, check_space};
use super::stored::require_stored_id;
use super::task_access::{TaskAccessError, TaskAction, check_task};
use super::time::now_millis;
use super::{AgentFileSummary, AgentFileTextError, CallerError, NewAgentFile, TaskTarget};
use crate::domain::stored::{stored_time, wire_time};
use crate::entity::{space, space_agent_file as agent_file, space_task as task};
use crate::operation::OperationAccess;
use crate::operation::{object_ref, object_refs};
use crate::repository::{AgentFileRepository, SpaceRepository, TaskRepository};
use crate::{
    AgentFileRole, Caller, OperationHandle, TenantError, TextSanitizer, Write, WriteOperation,
};
use crate::{FactName, Refs};

pub(super) const SCAN_UNFINISHED_CODE: &str = "file.scan_unfinished";
pub(super) const SECRET_FOUND_CODE: &str = "file.secret_found";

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
    #[error("Invalid cursor")]
    InvalidCursor,
    #[error("{}", match *.0 {
        "task" => "Expected a task key or ID.",
        _ => "Expected a task and file name in T-1/file form.",
    })]
    InvalidFilter(&'static str),
    #[error(transparent)]
    InvalidPageSize(#[from] super::PageSizeError),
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
    #[error("{detail}")]
    ScanUnfinished { detail: String },
    #[error("{detail}")]
    SecretFound { detail: String },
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
    #[error("{error}")]
    Text {
        field: &'static str,
        error: AgentFileTextError,
    },
    #[error("The file version was deleted")]
    VersionDeleted,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFile {
    pub id: String,
    pub key: String,
    pub agent_id: String,
    pub agent_name: String,
    pub file_name: String,
    pub summary: String,
    pub role: AgentFileRole,
    pub text: Option<String>,
    pub size: i64,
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

impl TryFrom<(agent_file::Model, String)> for AgentFile {
    type Error = DbErr;

    fn try_from((model, name): (agent_file::Model, String)) -> Result<Self, Self::Error> {
        Ok(Self::builder()
            .id(model.id.to_string())
            .key(format_key(KeyKind::File, model.number))
            .agent_id(model.agent_id.to_string())
            .agent_name(name)
            .file_name(model.file_name)
            .summary(model.summary)
            .role(AgentFileRole::try_from(model.role.as_str())?)
            .text(model.text)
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
    /// A retry hint when the key provider cannot serve this call.
    pub fn retry_after(&self) -> Option<Duration> {
        match self {
            Self::Storage(StorageError::KeysUnavailable { retry_after, .. }) => Some(*retry_after),
            _ => None,
        }
    }

    pub const fn code(&self) -> &'static str {
        match self {
            Self::Access(error) => error.code(),
            Self::Caller(error) => error.code(),
            Self::Database(_) | Self::Internal(_) => "server.internal",
            Self::InvalidCursor | Self::InvalidFilter(_) | Self::InvalidPageSize(_) => {
                "validation.failed"
            }
            Self::FileTooLarge => "file.too_large",
            Self::LargerThanDeclared => "file.larger_than_declared",
            Self::PartChanged { .. } => "file.part_changed",
            Self::PartMisaligned => "file.part_misaligned",
            Self::PartTooLarge => "validation.payload_too_large",
            Self::ScanUnfinished { .. } => SCAN_UNFINISHED_CODE,
            Self::SecretFound { .. } => SECRET_FOUND_CODE,
            Self::SentBelowReceived { .. } => "validation.failed",
            Self::Storage(StorageError::KeysUnavailable { .. }) => "storage.keys_unavailable",
            Self::Storage(_) => "server.internal",
            Self::StoreEnded => "file.store_ended",
            Self::StoreIncomplete { .. } => "file.store_incomplete",
            Self::VersionDeleted => "file.version_deleted",
            Self::NotFound => "agent_file.not_found",
            Self::NotUploaded => "agent_file.not_uploaded",
            Self::Tenant(error) => error.code(),
            Self::Text { .. } => "validation.failed",
        }
    }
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
    if let Some(location) = version_location(&file.storage_key)? {
        record_bytes(
            write.transaction(),
            &location,
            PurgeClass::Hour,
            SystemTime::now(),
        )
        .await?;
    }
    let fact_names = deleted_file_names(&file, &task);
    write.record_with_names(
        WriteOperation::DeleteAgentFile,
        &caller.tenant_id,
        vec![refs],
        fact_names,
    );
    Ok(())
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
    store: agent_file::ActiveModel,
) -> Result<(agent_file::Model, String, Vec<String>), AgentFileError> {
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
    let mut sanitizer = TextSanitizer::new();
    let key = format_key(KeyKind::File, number);
    let summary = clean_file_summary(input.summary, &key, &mut sanitizer)?;
    let mut text = input.text.map(String::from);
    sanitizer.clean_optional(&mut text, &format!("{key}'s image text"));
    let file = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .insert(agent_file::ActiveModel {
            id: store.id,
            space_id: Set(space_id),
            task_id: Set(task_id),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            number: Set(number),
            file_name: Set(input.file_name.into()),
            summary: Set(summary),
            role: Set(input.role.as_str().to_owned()),
            text: Set(text),
            storage_key: store.storage_key,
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
    Ok((file, title, sanitizer.into_removals()))
}

pub(super) async fn completed(
    transaction: &DatabaseTransaction,
    agent_file: agent_file::Model,
    task_title: String,
) -> Result<AgentFileCompleted, AgentFileError> {
    let names = agent_names(transaction, &[agent_file.space_id]).await?;
    let name = agent_name(&names, agent_file.agent_id)?;
    Ok(AgentFileCompleted {
        agent_file: AgentFile::try_from((agent_file, name))?,
        task_title,
    })
}

pub(super) fn agent_file_refs(file: &agent_file::Model) -> Refs {
    let mut refs = object_refs("file", file.id, Some(file.space_id));
    refs.outermost = Some(object_ref("task", file.task_id));
    refs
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

fn clean_file_summary(
    summary: AgentFileSummary,
    key: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<String, AgentFileError> {
    let mut summary = String::from(summary);
    sanitizer.clean(&mut summary, &format!("{key}'s description"));
    AgentFileSummary::try_from(summary)
        .map(String::from)
        .map_err(|error| AgentFileError::Text {
            field: "description",
            error,
        })
}

fn deleted_file_names(file: &agent_file::Model, task: &task::Model) -> BTreeMap<Uuid, FactName> {
    let task_scopes = vec![
        Scope {
            kind: ScopeKind::Space,
            id: file.space_id,
        },
        Scope {
            kind: ScopeKind::Record,
            id: task.id,
        },
    ];
    let mut file_scopes = task_scopes.clone();
    file_scopes.push(Scope {
        kind: ScopeKind::File,
        id: file.id,
    });
    BTreeMap::from([
        (
            file.id,
            FactName {
                name: file.file_name.clone(),
                scopes: file_scopes,
            },
        ),
        (
            task.id,
            FactName {
                name: task.title.clone(),
                scopes: task_scopes,
            },
        ),
    ])
}
