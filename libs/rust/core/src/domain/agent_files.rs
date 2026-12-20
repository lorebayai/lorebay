use std::collections::{BTreeMap, HashMap};
use std::slice::from_ref;
use std::time::{Duration, SystemTime};

use lorebay_storage::{PurgeClass, Scope, ScopeKind, StorageError};
use lorebay_types::Secret;
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_links::parse_link_audience;
use super::agent_file_stores::schedule_deleted_file_purge;
use super::agent_names::{agent_name, agent_names};
use super::comments::lock_task_pins_and_comments;
use super::key::{ItemRef, KeyKind, format_key};
use super::people::people_names;
use super::record_deletion::{DeletedRecord, RecordDeletion};
use super::space_access::{READ_ROLES, SpaceAccessError, check_space};
use super::space_state::{SpaceEntry, open_space};
use super::stored::require_stored_id;
use super::task_access::{TaskAccessError, TaskAction, check_task, check_task_party};
use super::time::now_millis;
use super::{
    AgentFileLink, AgentFileSummary, AgentFileTextError, CallerError, LinkRole, NewAgentFile,
    TaskTarget,
};
use crate::domain::stored::{stored_time, wire_time};
use crate::entity::{space, space_agent_file as agent_file, space_task as task};
use crate::operation::OperationAccess;
use crate::operation::{object_ref, object_refs};
use crate::repository::PinRepository;
use crate::repository::{
    AgentFileRepository, CommentRecordKey, CommentRepository, CommentTargetRepository,
    MemberRepository, SpaceRepository, TaskRepository,
};
use crate::{
    AgentFileRole, Caller, FreedBytes, OperationHandle, TenantError, TextSanitizer, Write,
    WriteOperation,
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<AgentFileRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scanned: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<AgentFileLink>,
    pub created_at: i64,
    pub completed_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileCompleted {
    #[serde(flatten)]
    pub agent_file: AgentFile,
    pub task_id: Secret<String>,
    pub task_title: String,
}

impl AgentFile {
    pub(super) fn from_row(
        model: agent_file::Model,
        agent_name: String,
        people: &HashMap<String, String>,
    ) -> Result<Self, DbErr> {
        if model.link_address.is_some() {
            Self::link_from_row(model, agent_name, people)
        } else {
            Self::stored_from_row(model, agent_name)
        }
    }

    fn link_from_row(
        model: agent_file::Model,
        agent_name: String,
        people: &HashMap<String, String>,
    ) -> Result<Self, DbErr> {
        let address = model
            .link_address
            .ok_or_else(|| DbErr::Type("Missing link address".into()))?;
        let sponsor_id = model
            .recorded_for_person_id
            .ok_or_else(|| DbErr::Type("Missing link sponsor".into()))?
            .to_string();
        let sponsor_name = people
            .get(&sponsor_id)
            .cloned()
            .ok_or_else(|| DbErr::Type("Missing link sponsor name".into()))?;
        let role = model.role.as_deref().map(LinkRole::try_from).transpose()?;
        let audience =
            parse_link_audience(model.link_audience.as_deref(), model.link_audience_people)?;
        let link = AgentFileLink::builder()
            .address(address)
            .source(model.link_source)
            .source_kind(model.link_source_kind)
            .title(model.link_title)
            .role(role)
            .version(model.link_version)
            .status(model.link_status)
            .status_at(model.link_status_at.map(wire_time))
            .audience(audience)
            .recorded_for_person_id(sponsor_id)
            .recorded_for_name(sponsor_name)
            .build();
        Ok(Self::builder()
            .id(model.id.to_string())
            .key(format_key(KeyKind::File, model.number))
            .agent_id(model.agent_id.to_string())
            .agent_name(agent_name)
            .file_name(None)
            .summary(model.summary)
            .role(None)
            .text(None)
            .size(None)
            .scanned(None)
            .link(Some(link))
            .created_at(wire_time(model.created_at))
            .completed_at(wire_time(
                model
                    .completed_at
                    .ok_or_else(|| DbErr::Type("Incomplete file time".into()))?,
            ))
            .build())
    }

    fn stored_from_row(model: agent_file::Model, agent_name: String) -> Result<Self, DbErr> {
        let file_name = model
            .file_name
            .ok_or_else(|| DbErr::Type("Missing file name".into()))?;
        let role = AgentFileRole::try_from(
            model
                .role
                .as_deref()
                .ok_or_else(|| DbErr::Type("Missing file role".into()))?,
        )?;
        let size = model
            .size
            .ok_or_else(|| DbErr::Type("Incomplete file size".into()))?;
        let completed_at = wire_time(
            model
                .completed_at
                .ok_or_else(|| DbErr::Type("Incomplete file time".into()))?,
        );
        Ok(Self::builder()
            .id(model.id.to_string())
            .key(format_key(KeyKind::File, model.number))
            .agent_id(model.agent_id.to_string())
            .agent_name(agent_name)
            .file_name(Some(file_name))
            .summary(model.summary)
            .role(Some(role))
            .text(model.text)
            .size(Some(size))
            .scanned(Some(model.scanned))
            .link(None)
            .created_at(wire_time(model.created_at))
            .completed_at(completed_at)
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
    let check = target.check(TaskAction::DeleteAgentFile);
    let locked_task = lock_task_pins_and_comments(write, caller, check).await?;
    let (task, role) = check_task_party(write.access(), caller, check).await?;
    if locked_task != Some(task.id) {
        return Err(AgentFileError::NotFound);
    }
    let item = ItemRef::parse(KeyKind::File, key);
    let file_repo = AgentFileRepository::builder()
        .connection(write.transaction())
        .build();
    let file = file_repo
        .completed_for_task_item(task.id, item)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    open_space(write, task.space_id, SpaceEntry::Target(role)).await?;
    let person_id = require_stored_id(caller.person_id())?;
    let deletion = RecordDeletion::builder()
        .tenant_id(task.tenant_id)
        .space_id(task.space_id)
        .id(file.id)
        .at_millis(write.now_millis()?)
        .target(DeletedRecord::File {
            task_id: task.id,
            person_id,
        })
        .build();
    delete_file_source(write.transaction(), &file, person_id, deletion.at_millis).await?;
    free_stored_bytes(write, &file).await?;
    deletion.record(write).await?;
    let fact_names = deleted_file_names(&file, &task);
    write.record_with_names(
        WriteOperation::DeleteAgentFile,
        &caller.tenant_id,
        vec![agent_file_refs(&file)],
        fact_names,
    );
    Ok(())
}

pub(super) async fn replay_file_deletion(
    tx: &DatabaseTransaction,
    deletion: &RecordDeletion,
    task_id: Uuid,
    person_id: Uuid,
) -> Result<(), AgentFileError> {
    let file = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .by_id(
            &deletion.tenant_id.to_string(),
            &deletion.id.to_string(),
            true,
        )
        .await?;
    if let Some((file, _)) =
        file.filter(|(file, _)| file.space_id == deletion.space_id && file.task_id == task_id)
    {
        delete_file_source(tx, &file, person_id, deletion.at_millis).await?;
    }
    Ok(())
}

async fn delete_file_source(
    tx: &DatabaseTransaction,
    file: &agent_file::Model,
    person_id: Uuid,
    at_millis: i64,
) -> Result<(), AgentFileError> {
    if file.completed_at.is_some() {
        tombstone_deleted_deliverable(tx, file, person_id, at_millis).await?;
    }
    AgentFileRepository::builder()
        .connection(tx)
        .build()
        .delete(file.id)
        .await?;
    PinRepository(tx)
        .delete_for_file(file.space_id, file.id)
        .await?;
    delete_file_comments(tx, file).await?;
    schedule_deleted_file_purge(tx, file, PurgeClass::Hour, SystemTime::now()).await
}

async fn tombstone_deleted_deliverable(
    tx: &DatabaseTransaction,
    file: &agent_file::Model,
    person_id: Uuid,
    at_millis: i64,
) -> Result<(), AgentFileError> {
    let person_id = person_id.to_string();
    let names = people_names(tx, &file.tenant_id.to_string(), from_ref(&person_id)).await?;
    let person = names
        .get(&person_id)
        .map_or("a former member", String::as_str);
    let at = stored_time(at_millis)?;
    let tombstone = format!("deleted by {person} · {}", at.format("%b %-d, %Y"));
    crate::repository::TaskResultDeliverableRepository::builder()
        .connection(tx)
        .build()
        .tombstone_for_files(
            from_ref(&file.id),
            &tombstone,
            &file_display_name(file),
            deleted_deliverable_role(file)?,
        )
        .await?;
    Ok(())
}

async fn free_stored_bytes(
    write: &Write<'_>,
    file: &agent_file::Model,
) -> Result<(), AgentFileError> {
    let Some(size) = file.size else {
        return Ok(());
    };
    let sponsor = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .by_agent(file.space_id, file.agent_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("Missing agent sponsor"))?
        .account_id;
    write
        .free_bytes(&[FreedBytes::builder()
            .id(file.id)
            .bytes(size as u64)
            .person_id(sponsor.to_string())
            .agent_id(Some(file.agent_id))
            .build()])
        .await?;
    Ok(())
}

async fn delete_file_comments(
    transaction: &sea_orm::DatabaseTransaction,
    file: &agent_file::Model,
) -> Result<(), DbErr> {
    let key = CommentRecordKey {
        tenant_id: file.tenant_id,
        kind: "file",
        record_id: file.id,
    };
    CommentRepository::builder()
        .connection(transaction)
        .build()
        .delete_record(key)
        .await?;
    CommentTargetRepository::builder()
        .connection(transaction)
        .build()
        .delete_record(key)
        .await
}

fn deleted_deliverable_role(model: &agent_file::Model) -> Result<&'static str, AgentFileError> {
    if model.link_address.is_some() {
        return Ok("link");
    }
    match model.role.as_deref() {
        Some("requested") => Ok("requested"),
        Some("supporting") => Ok("supporting"),
        other => Err(AgentFileError::Internal(anyhow::anyhow!(
            "Unexpected deliverable role on deleted file {}: {other:?}",
            model.id,
        ))),
    }
}

pub(super) async fn record_file_work(
    write: &mut Write<'_>,
    task: task::Model,
    time: i64,
) -> Result<String, AgentFileError> {
    let title = task.title.clone();
    let mut task = task.into_active_model();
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
    let mut task = check_task(
        write.access(),
        caller,
        target.check(TaskAction::RegisterAgentFile),
    )
    .await?;
    super::task_leases::renew(write, caller, &mut task).await?;
    let transaction = write.transaction();
    let title = task.title.clone();
    let tenant_id = task.tenant_id;
    let space_id = task.space_id;
    let task_id = task.id;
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
            tenant_id: Set(tenant_id),
            space_id: Set(space_id),
            task_id: Set(task_id),
            agent_id: Set(require_stored_id(caller.agent()?)?),
            number: Set(number),
            file_name: Set(Some(input.file_name.into())),
            summary: Set(Some(summary)),
            role: Set(Some(input.role.as_str().to_owned())),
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
    task_id: String,
    task_title: String,
) -> Result<AgentFileCompleted, AgentFileError> {
    let names = agent_names(transaction, &[agent_file.space_id]).await?;
    let name = agent_name(&names, agent_file.agent_id)?;
    Ok(AgentFileCompleted {
        agent_file: AgentFile::from_row(agent_file, name, &HashMap::new())?,
        task_id: task_id.into(),
        task_title,
    })
}

pub(super) async fn link_person_names(
    connection: &impl ConnectionTrait,
    tenant: &str,
    rows: &[agent_file::Model],
) -> Result<HashMap<String, String>, DbErr> {
    let ids: Vec<String> = rows
        .iter()
        .filter_map(|row| row.recorded_for_person_id.map(|id| id.to_string()))
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    people_names(connection, tenant, &ids).await
}

pub(super) fn file_display_name(model: &agent_file::Model) -> String {
    model
        .file_name
        .clone()
        .or_else(|| model.link_title.clone())
        .or_else(|| model.link_address.clone())
        .unwrap_or_default()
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
    completed_file_in_space(handle.transaction(), space.space.id, item)
        .await?
        .ok_or(AgentFileError::NotFound)
}

pub(super) async fn completed_file_in_space(
    transaction: &sea_orm::DatabaseTransaction,
    space_id: Uuid,
    item: ItemRef<'_>,
) -> Result<Option<agent_file::Model>, DbErr> {
    AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .completed_in_space(&space_id.to_string(), item)
        .await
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
                name: file_display_name(file),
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
