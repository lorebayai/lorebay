use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::slice::from_ref;
use std::time::Duration;

use lorebay_http::{IDEMPOTENCY_IN_PROGRESS, IdempotencyError};
use lorebay_messages::{Message, Value as MessageValue, message};
use lorebay_storage::{Scope, ScopeKind, StorageError};
use lorebay_types::{Secret, shown_characters};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::Serialize;
use serde_json::{Map, Value};
use thiserror::Error;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;
use uuid::Uuid;

use super::agent_file_links::parse_link_audience;
use super::agent_names::{agent_name, agent_names_for_caller};
use super::file_scan::{classify_file_kind, format_decimal_mb};
use super::id::encode_task_id;
use super::key::{ItemRef, KeyKind, format_key, is_key_shaped};
use super::people::{PeopleFlags, people_with_former};
use super::short_links::{LinkKind, reserve_link_token, short_link};
use super::space_access::{READ_ROLES, SpaceAccessError, SpaceRole, check_space};
use super::stored::require_stored_id;
use super::task_access::{TaskAccessError, TaskAction, check_task};
use super::time::now_millis;
use super::turned_down::TurnedDown;
use super::{
    AGENT_FILE_NAME_MAX_BYTES, AgentFileLink, AgentFileName, AgentFileSummary, AgentFileTextError,
    AgentMark, CallerError, LinkRole, NewAgentFile, TaskTarget,
};
use crate::domain::stored::{stored_time, wire_time};
use crate::entity::{
    space, space_agent_file as agent_file, space_agent_file_version as version, space_task as task,
};
use crate::operation::OperationAccess;
use crate::operation::{object_ref, object_refs};
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, SpaceRepository, TaskRepository,
};
use crate::{
    AgentFileRole, Caller, LibrarySettings, OperationHandle, TenantError, TextSanitizer, Write,
    WriteOperation, messages,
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
    #[error("{}", self.message().english())]
    DeleteConfirm(Box<super::FileVersionDeletePreview>),
    #[error("{}", self.message().english())]
    FileTooLarge { name: String, size: u64, limit: u64 },
    #[error("{}", detail.english())]
    GoalRefused { code: String, detail: Message },
    #[error("{}", self.message().english())]
    InProgress,
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error("{}", self.message().english())]
    InvalidCapture { file: Option<String>, task: String },
    #[error("{}", self.message().english())]
    InvalidCursor,
    #[error("{}", self.message().english())]
    InvalidFilter(&'static str),
    #[error(transparent)]
    InvalidPageSize(#[from] super::PageSizeError),
    #[error("{}", self.message().english())]
    InvalidReason(Option<crate::OverLimit>),
    #[error("{}", self.message().english())]
    InvalidVersion(&'static str),
    #[error("{}", self.message().english())]
    LargerThanDeclared,
    #[error("{}", self.message().english())]
    NotCheckFile,
    #[error("{}", self.message().english())]
    NotFound,
    #[error("{}", self.message().english())]
    NotLinkFile,
    #[error("{}", self.message().english())]
    NotTaskFile,
    #[error("{}", self.message().english())]
    NotUploaded,
    #[error("{}", self.message().english())]
    PartChanged { received: u64 },
    #[error("{}", self.message().english())]
    PartMisaligned,
    #[error("{}", self.message().english())]
    PartTooLarge { limit: u64 },
    #[error("{}", self.message().english())]
    PreviewChanged(Box<super::FileVersionDeletePreview>),
    #[error("{}", self.message().english())]
    RemovePreview {
        preview: Vec<lorebay_problem::PreviewItem>,
    },
    #[error("{}", detail.english())]
    ScanUnfinished { detail: Message },
    #[error("{}", detail.english())]
    SecretFound { detail: Message },
    #[error("{}", self.message().english())]
    SentBelowReceived { received: u64 },
    #[error(transparent)]
    Storage(StorageError),
    #[error("{}", self.message().english())]
    StoreEnded,
    #[error("{}", self.message().english())]
    StoreIncomplete { received: u64 },
    #[error("{}", self.message().english())]
    StoreNameTaken,
    #[error(transparent)]
    Tenant(#[from] TenantError),
    #[error("{error}")]
    Text {
        field: &'static str,
        error: AgentFileTextError,
    },
    #[error("{}", self.message().english())]
    TrimConfirm(Box<super::TrimPlan>),
    #[error("{}", self.message().english())]
    TrimPlanExpired,
    #[error("{}", self.message().english())]
    TrimReasonRequired,
    #[error("{}", self.message().english())]
    TrimRoleRequired { space: String },
    #[error("{}", self.message().english())]
    TrimRunning { space: String },
    #[error("{}", self.message().english())]
    TrimUnsupported,
    #[error("{}", tombstone.english())]
    VersionDeleted {
        tombstone: Message,
        tombstone_code: Option<String>,
        tombstone_values: Option<Map<String, Value>>,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FileVersionState {
    /// The work was canceled. Answered only; never stored.
    Canceled,
    /// The work was declined. Answered only; never stored.
    Declined,
    Draft,
    Final,
    Superseded,
}

impl FileVersionState {
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Canceled => "canceled",
            Self::Declined => "declined",
            Self::Draft => "draft",
            Self::Final => "final",
            Self::Superseded => "superseded",
        }
    }

    pub(super) fn from_db(state: &str) -> Result<Self, DbErr> {
        match state {
            "draft" => Ok(Self::Draft),
            "final" => Ok(Self::Final),
            "superseded" => Ok(Self::Superseded),
            _ => Err(DbErr::Type("Unknown file version state".into())),
        }
    }
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFile {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent_name: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub added_by: Option<FileAdder>,
    /// The Web API's alone: MCP's answers and the export leave the tool out.
    #[serde(skip)]
    pub agent_mark: Option<Box<AgentMark>>,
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
    pub version: Option<u64>,
    /// ID of the stored version represented by this file summary.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<FileVersionState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<AgentFileLink>,
    pub created_at: i64,
    pub completed_at: i64,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_from: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub restored_from_version: Option<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder, utoipa::ToSchema)]
#[builder(field_defaults(setter(into)))]
pub struct FileAdder {
    pub id: String,
    pub name: String,
    /// Set by a file read when the person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileCompleted {
    #[serde(flatten)]
    pub agent_file: AgentFile,
    pub task_id: Secret<String>,
    pub task_title: String,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
    #[serde(skip_serializing)]
    pub space_id: String,
    #[serde(skip_serializing)]
    pub store_id: String,
    #[serde(skip_serializing)]
    pub namespace_id: String,
}

impl AgentFile {
    pub(super) fn from_row(
        model: agent_file::Model,
        stored: Option<&version::Model>,
        agents: &HashMap<Uuid, String>,
        people: &HashMap<String, (String, bool)>,
        settings: &LibrarySettings,
    ) -> Result<Self, DbErr> {
        if model.link_address.is_some() {
            let name = agent_name(agents, file_agent(model.agent_id)?)?;
            Self::link_from_row(model, name, people, settings)
        } else {
            Self::stored_from_row(
                model,
                stored.ok_or_else(|| DbErr::Type("Missing file version".into()))?,
                (agents, people),
                settings,
            )
        }
    }

    fn link_from_row(
        model: agent_file::Model,
        agent_name: String,
        people: &HashMap<String, (String, bool)>,
        settings: &LibrarySettings,
    ) -> Result<Self, DbErr> {
        let address = model
            .link_address
            .ok_or_else(|| DbErr::Type("Missing link address".into()))?;
        let sponsor_id = model
            .recorded_for_person_id
            .ok_or_else(|| DbErr::Type("Missing link sponsor".into()))?
            .to_string();
        let (sponsor_name, sponsor_former) = people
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
            .recorded_for_former(sponsor_former)
            .build();
        Ok(Self::builder()
            .id(model.id.to_string())
            .key(format_key(KeyKind::File, model.number))
            .short_link(short_link(settings, LinkKind::File, &model.link_token))
            .agent_id(file_agent(model.agent_id)?.to_string())
            .agent_name(agent_name)
            .agent_mark(None)
            .file_name(None)
            .summary(model.summary)
            .role(None)
            .text(None)
            .size(None)
            .scanned(None)
            .version(None)
            .hash(None)
            .state(None)
            .link(Some(link))
            .created_at(wire_time(model.created_at))
            .completed_at(wire_time(
                model
                    .completed_at
                    .ok_or_else(|| DbErr::Type("Incomplete file time".into()))?,
            ))
            .build())
    }

    fn stored_from_row(
        model: agent_file::Model,
        stored: &version::Model,
        (agents, people): (&HashMap<Uuid, String>, &PeopleFlags),
        settings: &LibrarySettings,
    ) -> Result<Self, DbErr> {
        let file_name = model
            .file_name
            .ok_or_else(|| DbErr::Type("Missing file name".into()))?;
        let role = AgentFileRole::try_from(
            stored
                .role
                .as_deref()
                .ok_or_else(|| DbErr::Type("Missing file role".into()))?,
        )?;
        let size = stored
            .size
            .ok_or_else(|| DbErr::Type("Incomplete file size".into()))?;
        let completed_at = wire_time(
            stored
                .completed_at
                .ok_or_else(|| DbErr::Type("Incomplete file time".into()))?,
        );
        let name = stored
            .agent_id
            .map(|id| agent_name(agents, id))
            .transpose()?;
        let added_by = if stored.agent_id.is_none() {
            Some(file_adder(stored.person_id, people)?)
        } else {
            None
        };
        let restored_from_version = stored.restored_from.map(|number| number as u64);
        let restored_from = restored_from_version
            .zip(added_by.as_ref())
            .map(|(number, by)| restored_line(&by.name, number));
        Ok(Self::builder()
            .id(model.id.to_string())
            .key(format_key(KeyKind::File, model.number))
            .short_link(short_link(settings, LinkKind::File, &model.link_token))
            .agent_id(stored.agent_id.map(|id| id.to_string()))
            .agent_name(name)
            .added_by(added_by)
            .restored_from(restored_from)
            .restored_from_version(restored_from_version)
            .agent_mark(None)
            .file_name(Some(file_name))
            .summary(stored.summary.clone())
            .role(Some(role))
            .text(stored.text.clone())
            .size(Some(size))
            .scanned(stored.scanned)
            .version(stored.version_number.map(|number| number as u64))
            .version_id(Some(stored.id.to_string()))
            .hash(stored.content_hash.clone())
            .state(
                stored
                    .state
                    .as_deref()
                    .map(FileVersionState::from_db)
                    .transpose()?,
            )
            .link(None)
            .created_at(completed_at)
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
            StorageError::ScopeErased(_) => Self::VersionDeleted {
                tombstone: message!(messages, "file-version-deleted"),
                tombstone_code: None,
                tombstone_values: None,
            },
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
            Self::InvalidCapture { .. }
            | Self::InvalidCursor
            | Self::InvalidFilter(_)
            | Self::InvalidPageSize(_) => "validation.failed",
            Self::DeleteConfirm(_)
            | Self::InvalidReason(_)
            | Self::TrimConfirm(_)
            | Self::TrimReasonRequired => "validation.failed",
            Self::TrimPlanExpired => "file.trim_plan_expired",
            Self::TrimRoleRequired { .. } => "access.role_not_allowed",
            Self::TrimRunning { .. } => "file.trim_running",
            Self::TrimUnsupported => "server.feature_unsupported",
            Self::FileTooLarge { .. } => "file.too_large",
            Self::GoalRefused { code, .. } => match code.as_bytes() {
                b"knowledge.entry_removed" => "knowledge.entry_removed",
                b"knowledge.version_changed" => "knowledge.version_changed",
                _ => "validation.failed",
            },
            Self::InProgress => IDEMPOTENCY_IN_PROGRESS.code,
            Self::LargerThanDeclared => "file.larger_than_declared",
            Self::InvalidVersion(_)
            | Self::NotCheckFile
            | Self::NotLinkFile
            | Self::NotTaskFile
            | Self::RemovePreview { .. } => "validation.failed",
            Self::PartChanged { .. } => "file.part_changed",
            Self::PartMisaligned => "file.part_misaligned",
            Self::PartTooLarge { .. } => "validation.payload_too_large",
            Self::PreviewChanged(_) => "request.preview_changed",
            Self::ScanUnfinished { .. } => SCAN_UNFINISHED_CODE,
            Self::SecretFound { .. } => SECRET_FOUND_CODE,
            Self::SentBelowReceived { .. } => "validation.failed",
            Self::Storage(StorageError::KeysUnavailable { .. }) => "storage.keys_unavailable",
            Self::Storage(_) => "server.internal",
            Self::StoreEnded => "file.store_ended",
            Self::StoreIncomplete { .. } => "file.store_incomplete",
            Self::StoreNameTaken => "file.store_name_taken",
            Self::VersionDeleted { .. } => "file.version_deleted",
            Self::NotFound => "agent_file.not_found",
            Self::NotUploaded => "agent_file.not_uploaded",
            Self::Tenant(error) => error.code(),
            Self::Text { .. } => "validation.failed",
        }
    }

    /// The refusal's words; empty for failures answered as server or storage errors.
    pub fn message(&self) -> Message {
        match self {
            Self::Access(error) => error.message(),
            Self::Caller(error) => error.message(),
            Self::Database(_) | Self::Internal(_) => Message::default(),
            Self::Storage(StorageError::KeysUnavailable { .. }) => {
                message!(messages, "storage-keys-unavailable")
            }
            Self::Storage(_) => Message::default(),
            Self::DeleteConfirm(_) => message!(messages, "file-delete-confirm"),
            Self::PreviewChanged(_) => message!(messages, "core-preview-changed"),
            Self::TrimConfirm(_) => message!(messages, "file-trim-confirm"),
            Self::TrimPlanExpired => message!(messages, "file-trim-plan-expired"),
            Self::TrimReasonRequired => message!(messages, "file-trim-reason"),
            Self::TrimRoleRequired { space } => trim_role_message(space),
            Self::TrimRunning { space } => trim_running_message(space),
            Self::TrimUnsupported => message!(messages, "file-trim-unsupported"),
            Self::InvalidReason(Some(length)) => crate::TaskTextError::TooLong(*length).message(),
            Self::InvalidReason(None) => message!(messages, "file-delete-reason"),
            Self::FileTooLarge { name, size, limit } => message!(
                messages,
                "file-too-large",
                name = MessageValue::Text(name.clone()),
                size = MessageValue::Text(format_decimal_mb(*size)),
                limit = MessageValue::Size(*limit)
            ),
            Self::GoalRefused { detail, .. } => detail.clone(),
            Self::InProgress => IdempotencyError::InProgress.message(),
            Self::InvalidCapture { file, task } => invalid_capture_message(file.as_deref(), task),
            Self::InvalidCursor => message!(messages, "request-invalid-query-invalid-cursor"),
            Self::InvalidFilter(field) => invalid_filter_message(field),
            Self::InvalidPageSize(error) => error.message(),
            Self::InvalidVersion(_) => message!(messages, "file-version-invalid"),
            Self::LargerThanDeclared => message!(messages, "file-larger-than-declared"),
            Self::NotCheckFile => message!(messages, "core-validation-failed-file-not-check"),
            Self::RemovePreview { .. } => {
                message!(messages, "core-validation-failed-file-remove-preview")
            }
            Self::NotFound => message!(messages, "agent-file-not-found"),
            Self::NotLinkFile => message!(messages, "file-link-required"),
            Self::NotTaskFile => message!(messages, "file-restore-task-file"),
            Self::NotUploaded => message!(messages, "agent-file-not-uploaded"),
            Self::PartChanged { .. } => message!(messages, "file-part-changed"),
            Self::PartMisaligned => message!(messages, "file-part-misaligned"),
            Self::PartTooLarge { .. } => {
                message!(messages, "core-validation-payload-too-large-part")
            }
            Self::ScanUnfinished { detail } | Self::SecretFound { detail } => detail.clone(),
            Self::SentBelowReceived { .. } => {
                message!(messages, "core-validation-failed-sent-below-received")
            }
            Self::StoreEnded => message!(messages, "file-store-ended"),
            Self::StoreIncomplete { .. } => message!(messages, "file-store-incomplete"),
            Self::StoreNameTaken => message!(messages, "file-store-name-taken"),
            Self::Tenant(error) => error.message(),
            Self::Text { error, .. } => error.message(),
            Self::VersionDeleted { tombstone, .. } => tombstone.clone(),
        }
    }
}

impl AgentFileError {
    /// Whether the server failed, rather than refusing the caller or the bytes.
    pub fn is_server_fault(&self) -> bool {
        matches!(
            self,
            Self::Database(_)
                | Self::Internal(_)
                | Self::Storage(_)
                | Self::Tenant(TenantError::Database(_) | TenantError::Internal(_))
                | Self::Access(
                    TaskAccessError::Database(_)
                        | TaskAccessError::Internal(_)
                        | TaskAccessError::Space(
                            SpaceAccessError::Database(_)
                                | SpaceAccessError::Internal(_)
                                | SpaceAccessError::StalePlan
                                | SpaceAccessError::Tenant(
                                    TenantError::Database(_) | TenantError::Internal(_),
                                ),
                        ),
                )
        )
    }
}

pub(super) fn invalid_filter_message(field: &str) -> Message {
    match field {
        "task" => message!(messages, "core-validation-failed-file-filter-task"),
        "view" => message!(messages, "core-validation-failed-file-filter-view"),
        "space_id" => message!(messages, "core-validation-failed-file-filter-space-id"),
        _ => message!(messages, "core-validation-failed-file-filter-default"),
    }
}

fn invalid_capture_message(file: Option<&str>, task: &str) -> Message {
    match file {
        Some(file) => message!(
            messages,
            "core-validation-failed-file-not-copy",
            file = MessageValue::Text(file.to_owned()),
            task = MessageValue::Text(task.to_owned()),
        ),
        None => message!(
            messages,
            "core-validation-failed-file-not-copy-on-task",
            task = MessageValue::Text(task.to_owned()),
        ),
    }
}

pub(super) fn restored_line(name: &str, number: u64) -> String {
    message!(
        messages,
        "file-restored-from",
        name = MessageValue::Text(name.to_owned()),
        version = MessageValue::Text(number.to_string()),
    )
    .english()
}

pub(super) async fn record_file_work(
    write: &mut Write<'_>,
    task: task::Model,
    time: i64,
) -> Result<String, AgentFileError> {
    let title = task.title.clone();
    let latest = task.last_activity_at.max(stored_time(time)?);
    let mut task = task.into_active_model();
    task.last_activity_at = Set(latest);
    TaskRepository::builder()
        .connection(write.transaction())
        .build()
        .update(task)
        .await?;
    Ok(title)
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct RegisteredFile {
    pub file: agent_file::Model,
    pub version: version::Model,
    pub task: (String, String),
    pub removed: Vec<String>,
}

pub(super) async fn insert_registration(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewAgentFile,
    store: version::ActiveModel,
) -> Result<RegisteredFile, AgentFileError> {
    let (task, agent) = registration_task(write, caller, target).await?;
    let capture = input.capture;
    let core = &write.state().settings().core;
    let transaction = write.transaction();
    let mut sanitizer = TextSanitizer::new();
    let name = clean_file_name(input.file_name, &mut sanitizer)?;
    if agent.is_some()
        && !capture
        && input.summary.is_none()
        && classify_file_kind(&name) != "image"
    {
        return Err(AgentFileError::Text {
            field: "description",
            error: AgentFileTextError::Empty,
        });
    }
    let file = open_registration_parent(
        transaction,
        core.short_link_tries,
        &task,
        name.clone(),
        (agent.is_some(), capture),
    )
    .await?;
    let version = insert_registered_version(
        transaction,
        caller,
        (&task, &file, agent),
        (
            (input.summary, input.text.map(String::from), input.role),
            name,
            core.texts.summary,
        ),
        (store, &mut sanitizer),
    )
    .await?;
    write.record(
        WriteOperation::RegisterAgentFile,
        &caller.tenant_id,
        vec![agent_file_refs(&file)],
    );
    Ok(RegisteredFile::builder()
        .file(file)
        .version(version)
        .task((encode_task_id(task.random_id), task.title))
        .removed(sanitizer.into_removals())
        .build())
}

async fn insert_registered_version(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    (task, file, agent): (&task::Model, &agent_file::Model, Option<Uuid>),
    ((summary, mut text, input_role), name, summary_limit): (
        (Option<AgentFileSummary>, Option<String>, AgentFileRole),
        String,
        usize,
    ),
    (store, sanitizer): (version::ActiveModel, &mut TextSanitizer),
) -> Result<version::Model, AgentFileError> {
    let key = format_key(KeyKind::File, file.number);
    let summary = summary
        .map(|summary| clean_file_summary(summary, &key, sanitizer, summary_limit))
        .transpose()?;
    sanitizer.clean_optional(&mut text, &format!("{key}'s image text"));
    let role = agent.map_or(AgentFileRole::Supporting, |_| input_role);
    Ok(AgentFileVersionRepository::builder()
        .connection(transaction)
        .build()
        .insert(version::ActiveModel {
            tenant_id: Set(task.tenant_id),
            space_id: Set(task.space_id),
            task_id: Set(Some(task.id)),
            goal_id: Set(None),
            file_id: Set(file.id),
            chosen_name: Set(
                (agent.is_none() && file.file_name.as_deref() != Some(&name)).then_some(name),
            ),
            agent_id: Set(agent),
            person_id: Set(Some(require_stored_id(caller.person_id())?)),
            summary: Set(summary),
            role: Set(Some(role.as_str().to_owned())),
            text: Set(text),
            created_at: Set(Some(stored_time(now_millis()?)?)),
            scanned: Set(Some(false)),
            ..store
        })
        .await?)
}

async fn open_registration_parent(
    transaction: &DatabaseTransaction,
    tries: usize,
    task: &task::Model,
    name: String,
    (is_agent, capture): (bool, bool),
) -> Result<agent_file::Model, AgentFileError> {
    if is_agent {
        open_store_admission((transaction, tries), task, name, capture).await
    } else {
        open_person_store((transaction, tries), task, name).await
    }
}

async fn registration_task(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
) -> Result<(task::Model, Option<Uuid>), AgentFileError> {
    let action = if caller.is_agent() {
        TaskAction::RegisterAgentFile
    } else {
        TaskAction::AddFile
    };
    let mut task = check_task(write.access(), caller, target.check(action)).await?;
    let agent = if caller.is_agent() {
        super::task_leases::renew(write, caller, &mut task).await?;
        Some(require_stored_id(caller.agent()?)?)
    } else {
        None
    };
    Ok((task, agent))
}

async fn open_person_store(
    (transaction, tries): (&DatabaseTransaction, usize),
    task: &task::Model,
    requested: String,
) -> Result<agent_file::Model, AgentFileError> {
    let names = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .task_file_names((task.tenant_id, task.space_id, task.id))
        .await?
        .into_iter()
        .collect::<HashSet<_>>();
    let name = available_file_name(&names, requested)?;
    create_file_parent((transaction, tries), task, name, false).await
}

fn available_file_name(names: &HashSet<String>, name: String) -> Result<String, AgentFileError> {
    if !names.contains(&name) {
        return Ok(name);
    }
    let (stem, extension) = name
        .rmatch_indices('.')
        .next()
        .filter(|(dot, _)| *dot > 0 && !name[*dot..].contains('/') && !name[..*dot].ends_with('/'))
        .map_or((name.as_str(), ""), |(dot, _)| name.split_at(dot));
    for number in 2..=names.len() + 1 {
        let suffix = format!("-{number}");
        let (stem, extension) =
            if extension.len() + suffix.len() >= AGENT_FILE_NAME_MAX_BYTES - "file-".len() {
                (name.as_str(), "")
            } else {
                (stem, extension)
            };
        let limit = AGENT_FILE_NAME_MAX_BYTES - suffix.len() - extension.len();
        let trimmed = shown_characters(stem[..stem.floor_char_boundary(limit)].chars());
        let mut candidate = format!("{trimmed}{suffix}{extension}");
        if candidate
            .split('/')
            .next()
            .is_some_and(|level| is_key_shaped(KeyKind::File, level))
        {
            let trimmed =
                shown_characters(stem[..stem.floor_char_boundary(limit - "file-".len())].chars());
            candidate = format!("file-{trimmed}{suffix}{extension}");
        }
        if !names.contains(&candidate) {
            return AgentFileName::try_from(candidate)
                .map(String::from)
                .map_err(|error| AgentFileError::Text {
                    field: "name",
                    error,
                });
        }
    }
    Err(anyhow::anyhow!("No free file name").into())
}

async fn open_store_admission(
    (transaction, tries): (&DatabaseTransaction, usize),
    task: &task::Model,
    name: String,
    capture: bool,
) -> Result<agent_file::Model, AgentFileError> {
    if !capture {
        let files = AgentFileRepository::builder()
            .connection(transaction)
            .build();
        if let Some(file) = files.by_task_and_name(task.id, &name, true).await? {
            return Ok(file);
        }
    }
    create_file_parent((transaction, tries), task, name, capture).await
}

async fn create_file_parent(
    (transaction, tries): (&DatabaseTransaction, usize),
    task: &task::Model,
    name: String,
    capture: bool,
) -> Result<agent_file::Model, AgentFileError> {
    let link_token = reserve_link_token(transaction, LinkKind::File, tries).await?;
    let number = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(
            &task.space_id.to_string(),
            space::Column::NextAgentFileNumber,
        )
        .await?;
    Ok(AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .insert(agent_file::ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(task.tenant_id),
            space_id: Set(task.space_id),
            task_id: Set(Some(task.id)),
            goal_id: Set(None),
            check_id: Set(None),
            check_name: Set(None),
            number: Set(number),
            link_token: Set(link_token),
            file_name: Set(Some(name)),
            capture: Set(capture),
            created_at: Set(stored_time(now_millis()?)?),
            ..Default::default()
        })
        .await?)
}

pub(super) async fn completed(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    caller: &Caller,
    (file, stored): (agent_file::Model, &version::Model),
    (task_id, task_title): (String, String),
) -> Result<AgentFileCompleted, AgentFileError> {
    let names = agent_names_for_caller(transaction, &[file.space_id], caller).await?;
    let people = file_person_names(transaction, &caller.tenant_id, &[], [stored]).await?;
    let missing = completed_missing(&file, stored);
    Ok(AgentFileCompleted {
        agent_file: AgentFile::from_row(file, Some(stored), &names, &people, settings)?,
        task_id: task_id.into(),
        task_title,
        missing,
        space_id: stored.space_id.to_string(),
        store_id: stored.id.to_string(),
        namespace_id: stored.tenant_id.to_string(),
    })
}

fn completed_missing(file: &agent_file::Model, stored: &version::Model) -> Vec<String> {
    if stored.agent_id.is_none() || file.capture {
        return Vec::new();
    }
    let Some(name) = file.file_name.as_deref() else {
        return Vec::new();
    };
    let mut missing = Vec::new();
    if stored.summary.is_none() {
        missing.push(
            message!(
                messages,
                "file-missing-description",
                name = MessageValue::Text(name.to_owned()),
            )
            .english(),
        );
    }
    if classify_file_kind(name) == "image"
        && stored
            .text
            .as_deref()
            .is_none_or(|text| text.trim().is_empty())
    {
        missing.push(
            message!(
                messages,
                "file-missing-text",
                name = MessageValue::Text(name.to_owned()),
            )
            .english(),
        );
    }
    missing
}

/// A repeat can come after the work was declined or canceled, which the first answer can't.
pub(super) async fn replayed(
    transaction: &DatabaseTransaction,
    settings: &LibrarySettings,
    caller: &Caller,
    (file, stored): (agent_file::Model, &version::Model),
    task: (String, String),
) -> Result<AgentFileCompleted, AgentFileError> {
    let turned_down = TurnedDown::load(transaction, from_ref(&file)).await?;
    let id = file.id;
    let mut answer = completed(transaction, settings, caller, (file, stored), task).await?;
    turned_down.mark(id, &mut answer.agent_file);
    Ok(answer)
}

pub(super) fn file_agent(agent: Option<Uuid>) -> Result<Uuid, DbErr> {
    agent.ok_or_else(|| DbErr::Type("Missing file author".into()))
}

pub(super) async fn file_person_names<'a>(
    connection: &impl ConnectionTrait,
    tenant: &str,
    rows: &[agent_file::Model],
    versions: impl IntoIterator<Item = &'a version::Model>,
) -> Result<HashMap<String, (String, bool)>, DbErr> {
    let ids = file_person_ids(rows, versions);
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let keys: Vec<String> = ids.into_iter().map(|id| id.to_string()).collect();
    people_with_former(connection, tenant, &keys).await
}

fn file_person_ids<'a>(
    rows: &[agent_file::Model],
    versions: impl IntoIterator<Item = &'a version::Model>,
) -> BTreeSet<Uuid> {
    rows.iter()
        .filter_map(|row| row.recorded_for_person_id)
        .chain(
            versions
                .into_iter()
                .flat_map(|row| {
                    [
                        row.person_id.filter(|_| row.agent_id.is_none()),
                        row.deleted_by,
                    ]
                })
                .flatten(),
        )
        .collect()
}

pub(super) fn file_adder(
    person: Option<Uuid>,
    people: &HashMap<String, (String, bool)>,
) -> Result<FileAdder, DbErr> {
    let id = person
        .ok_or_else(|| DbErr::Type("Missing file author".into()))?
        .to_string();
    let (name, former) = people
        .get(&id)
        .cloned()
        .ok_or_else(|| DbErr::Type("Missing file author name".into()))?;
    Ok(FileAdder::builder()
        .id(id)
        .name(name)
        .former(former)
        .build())
}

pub(crate) fn file_display_name(model: &agent_file::Model) -> String {
    model
        .file_name
        .clone()
        .or_else(|| model.link_title.clone())
        .or_else(|| model.link_address.clone())
        .unwrap_or_default()
}

pub(super) fn version_record_id(row: &version::Model) -> Result<Uuid, DbErr> {
    match (row.task_id, row.goal_id, row.knowledge_id) {
        (Some(id), None, None) | (None, Some(id), None) | (None, None, Some(id)) => Ok(id),
        _ => Err(DbErr::Type(
            "File version record owner is inconsistent".into(),
        )),
    }
}

pub(super) fn agent_file_refs(file: &agent_file::Model) -> Refs {
    let mut refs = object_refs("file", file.id, Some(file.space_id));
    refs.outermost = match (file.task_id, file.goal_id, file.knowledge_id) {
        (Some(task_id), None, None) => Some(object_ref("task", task_id)),
        (None, Some(goal_id), None) => Some(object_ref("goal", goal_id)),
        (None, None, Some(entry_id)) => Some(object_ref("knowledge", entry_id)),
        _ => None,
    };
    refs
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(in crate::domain) struct AttachmentRegistration {
    pub(in crate::domain) tenant_id: Uuid,
    pub(in crate::domain) space_id: Uuid,
    pub(in crate::domain) parent: AttachmentParent,
    pub(in crate::domain) file_name: AgentFileName,
    pub(in crate::domain) store: version::ActiveModel,
    pub(in crate::domain) attach_call: serde_json::Value,
}

#[derive(Clone, Copy, Debug)]
pub(in crate::domain) enum AttachmentParent {
    Check { goal: Uuid, check: Uuid },
    Knowledge(Uuid),
}

impl AttachmentParent {
    fn columns(self) -> (Option<Uuid>, Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Check { goal, check } => (Some(goal), Some(check), None),
            Self::Knowledge(entry) => (None, None, Some(entry)),
        }
    }
}

pub(in crate::domain) async fn insert_attachment_registration(
    write: &mut Write<'_>,
    caller: &Caller,
    registration: AttachmentRegistration,
) -> Result<(agent_file::Model, version::Model), AgentFileError> {
    let tries = write.state().settings().core.short_link_tries;
    let transaction = write.transaction();
    let link_token = reserve_link_token(transaction, LinkKind::File, tries).await?;
    let number = SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(
            &registration.space_id.to_string(),
            space::Column::NextAgentFileNumber,
        )
        .await?;
    let file = insert_attachment_file_row(transaction, &registration, number, link_token).await?;
    let version = insert_attachment_version_row(transaction, caller, file.id, registration).await?;
    if file.knowledge_id.is_none() {
        write.record(
            WriteOperation::RegisterAgentFile,
            &caller.tenant_id,
            vec![agent_file_refs(&file)],
        );
    }
    Ok((file, version))
}

async fn insert_attachment_file_row(
    transaction: &DatabaseTransaction,
    registration: &AttachmentRegistration,
    number: i64,
    link_token: String,
) -> Result<agent_file::Model, AgentFileError> {
    let (goal, check, entry) = registration.parent.columns();
    Ok(AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .insert(agent_file::ActiveModel {
            id: Set(Uuid::now_v7()),
            tenant_id: Set(registration.tenant_id),
            space_id: Set(registration.space_id),
            task_id: Set(None),
            goal_id: Set(goal),
            check_id: Set(check),
            knowledge_id: Set(entry),
            number: Set(number),
            link_token: Set(link_token),
            file_name: Set(Some(String::from(registration.file_name.clone()))),
            created_at: Set(stored_time(now_millis()?)?),
            ..Default::default()
        })
        .await?)
}

async fn insert_attachment_version_row(
    transaction: &DatabaseTransaction,
    caller: &Caller,
    file_id: Uuid,
    registration: AttachmentRegistration,
) -> Result<version::Model, AgentFileError> {
    let (goal, _, entry) = registration.parent.columns();
    Ok(AgentFileVersionRepository::builder()
        .connection(transaction)
        .build()
        .insert(version::ActiveModel {
            tenant_id: Set(registration.tenant_id),
            space_id: Set(registration.space_id),
            task_id: Set(None),
            goal_id: Set(goal),
            knowledge_id: Set(entry),
            file_id: Set(file_id),
            agent_id: Set(None),
            person_id: Set(Some(require_stored_id(caller.person_id())?)),
            summary: Set(None),
            role: Set(Some(AgentFileRole::Supporting.as_str().to_owned())),
            text: Set(None),
            created_at: Set(Some(stored_time(now_millis()?)?)),
            scanned: Set(Some(false)),
            attach_call: Set(Some(registration.attach_call)),
            ..registration.store
        })
        .await?)
}

pub(in crate::domain) fn numbered_file_name(
    names: &HashSet<String>,
    name: String,
) -> Result<String, AgentFileError> {
    available_file_name(names, name)
}

pub(super) async fn path_file(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    item: ItemRef<'_>,
) -> Result<agent_file::Model, AgentFileError> {
    let access = OperationAccess::Read(handle);
    let space = check_space(access, caller, space, READ_ROLES).await?;
    let repository = AgentFileRepository::builder()
        .connection(handle.transaction())
        .build();
    let file = repository
        .in_space(&space.space.id.to_string(), item)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_attachment_access(&repository, (caller, space.role), &file).await?;
    Ok(file)
}

/// Answers `NotFound` for a Knowledge attachment the caller may not read.
pub(super) async fn check_attachment_access(
    repository: &AgentFileRepository<'_, DatabaseTransaction>,
    (caller, role): (&Caller, SpaceRole),
    file: &agent_file::Model,
) -> Result<(), AgentFileError> {
    if file.knowledge_id.is_none() {
        return Ok(());
    }
    let reader = if caller.is_agent() {
        None
    } else {
        Some((require_stored_id(caller.person_id())?, role))
    };
    if !repository.attachment_readable(file, reader).await? {
        return Err(AgentFileError::NotFound);
    }
    Ok(())
}

fn clean_file_name(
    name: AgentFileName,
    sanitizer: &mut TextSanitizer,
) -> Result<String, AgentFileError> {
    let mut name = String::from(name);
    sanitizer.clean(&mut name, "the file's name");
    AgentFileName::try_from(name)
        .map(String::from)
        .map_err(|error| AgentFileError::Text {
            field: "name",
            error,
        })
}

fn clean_file_summary(
    summary: AgentFileSummary,
    key: &str,
    sanitizer: &mut TextSanitizer,
    limit: usize,
) -> Result<String, AgentFileError> {
    let mut summary = String::from(summary);
    sanitizer.clean(&mut summary, &format!("{key}'s description"));
    let summary = String::from(AgentFileSummary::try_from(summary).map_err(|error| {
        AgentFileError::Text {
            field: "description",
            error,
        }
    })?);
    crate::check_length(&summary, limit).map_err(|over| AgentFileError::Text {
        field: "description",
        error: AgentFileTextError::TooManyCharacters(over),
    })?;
    Ok(summary)
}

pub(super) fn deleted_file_names(
    file: &agent_file::Model,
    task: &task::Model,
) -> BTreeMap<Uuid, FactName> {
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

fn trim_role_message(space: &str) -> Message {
    message!(
        messages,
        "file-trim-role",
        space = MessageValue::Text(space.to_owned())
    )
}

fn trim_running_message(space: &str) -> Message {
    message!(
        messages,
        "file-trim-running",
        space = MessageValue::Text(space.to_owned())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn available_file_name_cleans_truncated_joiner() {
        let name = format!("{}👩‍💻", "a".repeat(244));
        let taken = HashSet::from([name.clone()]);
        assert_eq!(
            available_file_name(&taken, name).unwrap(),
            format!("{}👩-2", "a".repeat(244))
        );
    }
}
