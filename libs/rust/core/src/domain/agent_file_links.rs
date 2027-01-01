use std::collections::HashMap;
use std::slice::from_ref;

use chrono::DateTime;
use lorebay_storage::{PurgeClass, covering_tombstones};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::agent_file_reports::{LinkReport, LinkReports};
use super::agent_file_stores::{cleanup_file_versions, unknown_file, version_scopes};
use super::agent_files::{agent_file_refs, file_person_names, record_file_work};
use super::agent_names::agent_names_for_caller;
use super::key::{ItemRef, KeyKind, format_key};
use super::short_links::{LinkKind, reserve_link_token};
use super::space_access::{READ_ROLES, SpaceAccessError, check_space};
use super::stored::{require_stored_id, stored_time};
use super::task_access::{TaskAction, check_task};
use super::turned_down::TurnedDown;
use super::{
    AGENT_FILE_NAME_MAX_BYTES, AgentFile, AgentFileError, AgentFileSummary, AgentFileTextError,
    LinkRole, TaskTarget,
};
use crate::entity::{
    space, space_agent_file as agent_file, space_agent_file_version as version, space_task,
};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentArrivalRepository, AgentFileReportRepository, AgentFileRepository,
    AgentFileVersionRepository, GoalFindingRepository, SpaceRepository,
};
use crate::text_safety::strip_hidden_text;
use crate::{
    CallTarget, Caller, LibraryState, TargetKind, TextSanitizer, TextSettings, Write,
    WriteOperation, check_bytes_changed, check_changed, find_first_secret,
};

const VERSION_PROMPT: &str = "Record a version or \"live\" if this link follows the latest.";

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkAddress {
    value: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LinkText {
    value: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LinkAudience {
    Org,
    People { people: Vec<String> },
    Restricted,
    Space,
    Unknown,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewLinkCapture {
    pub file_id: String,
    pub taken_at: i64,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LinkCapture {
    pub file_id: String,
    pub key: String,
    pub name: String,
    pub kind: String,
    pub version: u64,
    pub taken_at: i64,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_cut: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewAgentFileLink {
    pub address: LinkAddress,
    #[builder(default = None)]
    pub source: Option<LinkText>,
    #[builder(default = None)]
    pub source_kind: Option<LinkText>,
    #[builder(default = None)]
    pub title: Option<LinkText>,
    #[builder(default = None)]
    pub summary: Option<AgentFileSummary>,
    #[builder(default = None)]
    pub role: Option<LinkRole>,
    #[builder(default = None)]
    pub version: Option<LinkText>,
    #[builder(default = None)]
    pub status: Option<LinkText>,
    #[builder(default = None)]
    pub status_at: Option<i64>,
    #[builder(default = None)]
    pub audience: Option<LinkAudience>,
    #[builder(default = None)]
    pub capture: Option<NewLinkCapture>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileLink {
    pub address: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<LinkRole>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audience: Option<LinkAudience>,
    pub recorded_for_person_id: String,
    pub recorded_for_name: String,
    /// Set by a file read when the person has left or was removed from the tenant.
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub recorded_for_former: bool,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub reports: Vec<LinkReport>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<LinkCapture>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileLinkOutcome {
    #[serde(flatten)]
    pub file: AgentFile,
    pub task_title: String,
    pub omitted: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version_prompt: Option<&'static str>,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    #[serde(skip_serializing)]
    pub created: bool,
}

impl LinkAddress {
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

impl From<LinkAddress> for String {
    fn from(value: LinkAddress) -> Self {
        value.value
    }
}

impl TryFrom<String> for LinkAddress {
    type Error = AgentFileTextError;

    fn try_from(mut value: String) -> Result<Self, Self::Error> {
        strip_hidden_text(&mut value);
        super::reject_nul(&value, || AgentFileTextError::NulByte)?;
        if value.trim().is_empty() {
            return Err(AgentFileTextError::Empty);
        }
        if value.trim() != value {
            return Err(AgentFileTextError::NotHttpAddress);
        }
        let parsed = Url::parse(&value).map_err(|_| AgentFileTextError::NotHttpAddress)?;
        if !matches!(parsed.scheme(), "http" | "https") || !parsed.has_host() {
            return Err(AgentFileTextError::NotHttpAddress);
        }
        if find_first_secret(&value).is_some() {
            return Err(AgentFileTextError::AddressContainsSecret);
        }
        Ok(Self { value })
    }
}

impl From<LinkText> for String {
    fn from(value: LinkText) -> Self {
        value.value
    }
}

impl TryFrom<String> for LinkText {
    type Error = AgentFileTextError;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        super::reject_nul(&value, || AgentFileTextError::NulByte)?;
        if value.trim().is_empty() {
            return Err(AgentFileTextError::Empty);
        }
        Ok(Self { value })
    }
}

impl LinkAudience {
    /// Builds a validated `people` audience of non-empty names; recording refuses more than `files.advanced.link_people`.
    pub fn people(people: Vec<String>) -> Result<Self, AgentFileTextError> {
        let audience = Self::People { people };
        audience.validate()?;
        Ok(audience)
    }

    pub fn validate(&self) -> Result<(), AgentFileTextError> {
        let Self::People { people } = self else {
            return Ok(());
        };
        if people.is_empty() {
            return Err(AgentFileTextError::Empty);
        }
        for person in people {
            super::reject_nul(person, || AgentFileTextError::NulByte)?;
            if person.trim().is_empty() {
                return Err(AgentFileTextError::Empty);
            }
            if person.len() > AGENT_FILE_NAME_MAX_BYTES {
                return Err(AgentFileTextError::TooManyBytes(crate::OverLimit {
                    actual: person.len(),
                    limit: AGENT_FILE_NAME_MAX_BYTES,
                }));
            }
        }
        Ok(())
    }
}

/// Parses an RFC 3339 `status_at` timestamp into UTC milliseconds.
pub fn parse_link_status_at(value: &str) -> Result<i64, AgentFileTextError> {
    let parsed =
        DateTime::parse_from_rfc3339(value).map_err(|_| AgentFileTextError::InvalidTimestamp)?;
    let millis = parsed.timestamp_millis();
    stored_time(millis).map_err(|_| AgentFileTextError::InvalidTimestamp)?;
    Ok(millis)
}

/// Records or updates an external link on a task held by the calling agent.
pub async fn link_agent_file(
    write: &mut Write<'_>,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewAgentFileLink,
) -> Result<AgentFileLinkOutcome, AgentFileError> {
    write
        .begin_operation(caller, WriteOperation::LinkFile, target.into())
        .await??;
    let agent_id = require_stored_id(caller.agent()?)?;
    let sponsor_id = require_stored_id(caller.person_id())?;
    let mut task = check_task(
        write.access(),
        caller,
        target.check(TaskAction::RegisterAgentFile),
    )
    .await?;
    super::task_leases::renew(write, caller, &mut task).await?;
    let now = write.now_millis()?;
    let (row, created, removed) =
        save_link(write, &task, (agent_id, sponsor_id), input, now).await?;
    super::agent_file_stores::resolve_file_version(write.transaction(), &row, None).await?;
    let task_title = record_file_work(write, task, now).await?;
    write.record_metadata(
        WriteOperation::LinkFile,
        &caller.tenant_id,
        vec![agent_file_refs(&row)],
        [("created".into(), Value::Bool(created))].into(),
    );
    build_link_outcome(
        write.transaction(),
        write.state().settings(),
        caller,
        row,
        LinkOutcomeContext {
            task_title,
            removed,
            created,
        },
    )
    .await
}

async fn save_link(
    write: &mut Write<'_>,
    task: &space_task::Model,
    (agent_id, sponsor_id): (Uuid, Uuid),
    mut input: NewAgentFileLink,
    now: i64,
) -> Result<(agent_file::Model, bool, Vec<String>), AgentFileError> {
    let repo = AgentFileRepository::builder()
        .connection(write.transaction())
        .build();
    let existing = repo
        .by_task_and_link_address(task.id, input.address.as_str())
        .await?;
    // Reserve before next_or_existing_number locks space to keep short_link -> space lock order.
    let link_token = reserve_if_new(write, existing.is_none()).await?;
    let number =
        next_or_existing_number(write.transaction(), existing.as_ref(), task.space_id).await?;
    let capture_input = input.capture.take();
    let most = write.state().settings().core.files.link_people;
    let texts = write.state().settings().core.texts.clone();
    let cleaned = clean_link_input(
        input,
        &format_key(KeyKind::File, number),
        most,
        existing.as_ref(),
        &texts,
    )?;
    let locked =
        prepare_and_lock_capture(write.transaction(), task, existing.as_ref(), capture_input)
            .await?;
    let prev = locked
        .existing
        .as_ref()
        .map(|row| (row.agent_id, row.link_capture_version_id));
    let (new_capture, old_version) = (locked.new_capture, locked.old_version);
    let now_time = stored_time(now)?;
    let (row, created) = persist_link(
        write.transaction(),
        locked.existing,
        LinkPersist {
            tenant_id: task.tenant_id,
            space_id: task.space_id,
            task_id: task.id,
            agent_id,
            sponsor_id,
            number,
            link_token,
            now: now_time,
            capture: new_capture,
            fields: cleaned.fields,
        },
    )
    .await?;
    let (prev_agent_id, prev_capture_id) = prev.unwrap_or((None, None));
    let capture_changed =
        new_capture.is_some_and(|(new_ver_id, _)| prev_capture_id != Some(new_ver_id));
    settle_replaced_link_copy(
        write,
        (task.tenant_id, row.id, now_time),
        (created, capture_changed, prev_agent_id),
        old_version,
    )
    .await?;
    Ok((row, created, cleaned.removed))
}

async fn settle_replaced_link_copy(
    write: &mut Write<'_>,
    (tenant_id, file_id, now_time): (Uuid, Uuid, DateTimeWithTimeZone),
    (created, capture_changed, previous_agent_id): (bool, bool, Option<Uuid>),
    old_version: Option<version::Model>,
) -> Result<(), AgentFileError> {
    if !capture_changed {
        return Ok(());
    }
    // Clear after persist_link locks `space_agent_file` so lock order matches report/withdraw.
    if !created {
        clear_reports_for_link(write, tenant_id, previous_agent_id, file_id).await?;
    }
    if let Some(old_ver) = old_version {
        free_replaced_copy(write, tenant_id, old_ver, now_time).await?;
    }
    Ok(())
}

enum PreparedCapture {
    None {
        existing_id: Option<Uuid>,
    },
    Replace {
        existing_id: Option<Uuid>,
        candidate_id: Uuid,
        old_file_id: Option<Uuid>,
        taken_at: DateTimeWithTimeZone,
        file_ids: Vec<Uuid>,
    },
}

struct LockedCapture {
    existing: Option<agent_file::Model>,
    new_capture: Option<(Uuid, DateTimeWithTimeZone)>,
    old_version: Option<version::Model>,
}

async fn prepare_and_lock_capture(
    tx: &DatabaseTransaction,
    task: &space_task::Model,
    existing: Option<&agent_file::Model>,
    capture: Option<NewLinkCapture>,
) -> Result<LockedCapture, AgentFileError> {
    let prepared = prepare_capture(tx, task, existing, capture).await?;
    lock_capture_rows(tx, task, prepared).await
}

async fn prepare_capture(
    tx: &DatabaseTransaction,
    task: &space_task::Model,
    existing: Option<&agent_file::Model>,
    capture: Option<NewLinkCapture>,
) -> Result<PreparedCapture, AgentFileError> {
    let existing_id = existing.map(|row| row.id);
    let Some(capture) = capture else {
        return Ok(PreparedCapture::None { existing_id });
    };
    let taken_at = stored_time(capture.taken_at).map_err(|_| AgentFileError::Text {
        field: "capture.taken_at",
        error: AgentFileTextError::InvalidTimestamp,
    })?;
    let task_key = format_key(KeyKind::Task, task.number);
    let repo = AgentFileRepository::builder().connection(tx).build();
    let candidate = repo
        .in_space(
            &task.space_id.to_string(),
            ItemRef::parse(KeyKind::File, &capture.file_id),
        )
        .await?
        .filter(|row| row.tenant_id == task.tenant_id && row.space_id == task.space_id)
        .ok_or_else(|| AgentFileError::InvalidCapture {
            file: None,
            task: task_key,
        })?;
    let old_file_id = if let Some(old_ver_id) = existing.and_then(|row| row.link_capture_version_id)
    {
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .by_id(old_ver_id, false)
            .await?
            .map(|row| row.file_id)
    } else {
        None
    };
    let mut file_ids = vec![candidate.id];
    file_ids.extend(existing_id);
    file_ids.extend(old_file_id);
    file_ids.sort_unstable();
    file_ids.dedup();
    Ok(PreparedCapture::Replace {
        existing_id,
        candidate_id: candidate.id,
        old_file_id,
        taken_at,
        file_ids,
    })
}

async fn lock_capture_rows(
    tx: &DatabaseTransaction,
    task: &space_task::Model,
    prepared: PreparedCapture,
) -> Result<LockedCapture, AgentFileError> {
    let repo = AgentFileRepository::builder().connection(tx).build();
    let (existing_id, candidate_id, old_file_id, taken_at, file_ids) = match prepared {
        PreparedCapture::None { existing_id } => {
            let locked = match existing_id {
                Some(id) => repo.lock_by_ids_asc(&[id]).await?.into_iter().next(),
                None => None,
            };
            return Ok(LockedCapture {
                existing: locked,
                new_capture: None,
                old_version: None,
            });
        }
        PreparedCapture::Replace {
            existing_id,
            candidate_id,
            old_file_id,
            taken_at,
            file_ids,
        } => (existing_id, candidate_id, old_file_id, taken_at, file_ids),
    };
    let files_map: HashMap<Uuid, agent_file::Model> = repo
        .lock_by_ids_asc(&file_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let locked_existing = existing_id.and_then(|id| files_map.get(&id)).cloned();
    let task_key = format_key(KeyKind::Task, task.number);
    let new_copy = files_map
        .get(&candidate_id)
        .filter(|row| row.tenant_id == task.tenant_id && row.space_id == task.space_id)
        .ok_or_else(|| AgentFileError::InvalidCapture {
            file: None,
            task: task_key,
        })?;
    let old_ver_id = locked_existing
        .as_ref()
        .and_then(|row| row.link_capture_version_id);
    let (validated_ver_id, old_version) = lock_capture_versions(
        tx,
        &repo,
        task,
        (existing_id, old_file_id),
        (new_copy, old_ver_id),
    )
    .await?;
    Ok(LockedCapture {
        existing: locked_existing,
        new_capture: Some((validated_ver_id, taken_at)),
        old_version,
    })
}

async fn lock_capture_versions(
    tx: &DatabaseTransaction,
    repo: &AgentFileRepository<'_, DatabaseTransaction>,
    task: &space_task::Model,
    (existing_id, old_file_id): (Option<Uuid>, Option<Uuid>),
    (new_copy, old_ver_id): (&agent_file::Model, Option<Uuid>),
) -> Result<(Uuid, Option<version::Model>), AgentFileError> {
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let new_ver_id = versions
        .latest_live_version((task.tenant_id, new_copy.id))
        .await?
        .map(|(id, _)| id);
    let mut ver_ids: Vec<Uuid> = new_ver_id.into_iter().chain(old_ver_id).collect();
    ver_ids.sort_unstable();
    ver_ids.dedup();
    let locked_versions: HashMap<Uuid, version::Model> = if ver_ids.is_empty() {
        HashMap::new()
    } else {
        versions
            .lock_ids(ver_ids)
            .await?
            .into_iter()
            .map(|row| (row.id, row))
            .collect()
    };
    let new_ver = new_ver_id.and_then(|id| locked_versions.get(&id));
    let validated_ver_id =
        validate_locked_capture(tx, repo, (task, existing_id), new_copy, new_ver).await?;
    let old_version = old_ver_id
        .and_then(|id| locked_versions.get(&id))
        .filter(|row| old_file_id == Some(row.file_id))
        .cloned();
    Ok((validated_ver_id, old_version))
}

async fn validate_locked_capture(
    tx: &DatabaseTransaction,
    repo: &AgentFileRepository<'_, DatabaseTransaction>,
    (task, existing_id): (&space_task::Model, Option<Uuid>),
    new_copy: &agent_file::Model,
    new_ver: Option<&version::Model>,
) -> Result<Uuid, AgentFileError> {
    let task_key = format_key(KeyKind::Task, task.number);
    let file_key = format_key(KeyKind::File, new_copy.number);
    let invalid = || AgentFileError::InvalidCapture {
        file: Some(file_key.clone()),
        task: task_key.clone(),
    };
    if !new_copy.capture || new_copy.task_id != Some(task.id) {
        return Err(invalid());
    }
    let Some(ver) = new_ver else {
        return Err(invalid());
    };
    if ver.completed_at.is_none()
        || ver.refused_at.is_some()
        || ver.erased_at.is_some()
        || !covering_tombstones(tx, &version_scopes(ver))
            .await
            .map_err(AgentFileError::from)?
            .is_empty()
    {
        return Err(invalid());
    }
    if repo
        .find_by_capture_version(task.tenant_id, ver.id, existing_id)
        .await?
        .is_some()
    {
        return Err(invalid());
    }
    Ok(ver.id)
}

async fn free_replaced_copy(
    write: &mut Write<'_>,
    tenant_id: Uuid,
    old_ver: version::Model,
    now: DateTimeWithTimeZone,
) -> Result<(), AgentFileError> {
    let tx = write.transaction();
    if GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .has_evidence_version(tenant_id, old_ver.id)
        .await?
    {
        return Ok(());
    }
    cleanup_file_versions(
        tx,
        write.entitlements(),
        from_ref(&old_ver),
        PurgeClass::Hour,
        now.into(),
    )
    .await?;
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .delete_ids_in_tenant(tenant_id, vec![old_ver.id])
        .await?;
    AgentFileRepository::builder()
        .connection(tx)
        .build()
        .delete_ids_in_tenant(tenant_id, vec![old_ver.file_id])
        .await?;
    Ok(())
}

async fn reserve_if_new(
    write: &mut Write<'_>,
    is_new: bool,
) -> Result<Option<String>, AgentFileError> {
    if !is_new {
        return Ok(None);
    }
    Ok(Some(
        reserve_link_token(
            write.transaction(),
            LinkKind::File,
            write.state().settings().core.short_link_tries,
        )
        .await?,
    ))
}

async fn clear_reports_for_link(
    write: &mut Write<'_>,
    tenant_id: Uuid,
    previous_agent_id: Option<Uuid>,
    file_id: Uuid,
) -> Result<(), DbErr> {
    AgentFileReportRepository::builder()
        .connection(write.transaction())
        .build()
        .clear_for_file(tenant_id, file_id)
        .await?;
    if let Some(previous_agent_id) = previous_agent_id {
        AgentArrivalRepository::builder()
            .connection(write.transaction())
            .build()
            .delete_unacknowledged_link_reports(tenant_id, previous_agent_id, file_id, None)
            .await?;
    }
    Ok(())
}

/// Reads a committed link record for idempotent write replay.
pub async fn read_linked_agent_file(
    state: &LibraryState,
    caller: &Caller,
    file_id: &str,
) -> Result<AgentFileLinkOutcome, AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::LinkFile,
            CallTarget::Object(TargetKind::File, file_id),
            async |handle| {
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let (row, task) = AgentFileRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .with_task(&caller.tenant_id, file_id)
                    .await?
                    .filter(|(row, _)| row.link_address.is_some())
                    .ok_or(AgentFileError::NotFound)?;
                check_space(
                    OperationAccess::Read(handle),
                    caller,
                    &row.space_id.to_string(),
                    READ_ROLES,
                )
                .await
                .map_err(|error| unknown_file(error.into()))?;
                super::agent_file_stores::resolve_file_version(handle.transaction(), &row, None)
                    .await?;
                let turned_down = TurnedDown::load(handle.transaction(), from_ref(&row)).await?;
                let id = row.id;
                let mut outcome = build_link_outcome(
                    handle.transaction(),
                    state.settings(),
                    caller,
                    row,
                    LinkOutcomeContext {
                        task_title: task.title,
                        removed: Vec::new(),
                        created: false,
                    },
                )
                .await?;
                turned_down.mark(id, &mut outcome.file);
                Ok(outcome)
            },
        )
        .await
}

pub(super) fn parse_link_audience(
    kind: Option<&str>,
    people: Option<Value>,
) -> Result<Option<LinkAudience>, DbErr> {
    match (kind, people) {
        (None, None) => Ok(None),
        (Some("space"), None) => Ok(Some(LinkAudience::Space)),
        (Some("org"), None) => Ok(Some(LinkAudience::Org)),
        (Some("restricted"), None) => Ok(Some(LinkAudience::Restricted)),
        (Some("unknown"), None) => Ok(Some(LinkAudience::Unknown)),
        (Some("people"), Some(value)) => {
            let people = serde_json::from_value::<Vec<String>>(value)
                .map_err(|error| DbErr::Type(error.to_string()))?;
            Ok(Some(LinkAudience::People { people }))
        }
        _ => Err(DbErr::Type("Invalid link audience".into())),
    }
}

struct CleanedLinkFields {
    address: String,
    source: Option<String>,
    source_kind: Option<String>,
    title: Option<String>,
    summary: Option<String>,
    role: Option<String>,
    version: Option<String>,
    status: Option<String>,
    status_at: Option<DateTimeWithTimeZone>,
    audience: Option<String>,
    audience_people: Option<Value>,
}

struct CleanedLinkInput {
    fields: CleanedLinkFields,
    removed: Vec<String>,
}

struct LinkPersist {
    tenant_id: Uuid,
    space_id: Uuid,
    task_id: Uuid,
    agent_id: Uuid,
    sponsor_id: Uuid,
    number: i64,
    link_token: Option<String>,
    now: DateTimeWithTimeZone,
    capture: Option<(Uuid, DateTimeWithTimeZone)>,
    fields: CleanedLinkFields,
}

fn clean_link_input(
    input: NewAgentFileLink,
    key: &str,
    most_people: usize,
    existing: Option<&agent_file::Model>,
    texts: &TextSettings,
) -> Result<CleanedLinkInput, AgentFileError> {
    let mut sanitizer = TextSanitizer::new();
    let (source, source_kind) =
        clean_link_byte_fields(&input, existing, texts, key, &mut sanitizer)?;
    let audience = clean_audience(input.audience, most_people, key, &mut sanitizer)?;
    let title = clean_link_text(
        (input.title, "title", key),
        &mut sanitizer,
        (
            existing.and_then(|row| row.link_title.as_deref()),
            texts.link_detail,
        ),
    )?;
    let summary = clean_link_summary(
        input.summary,
        key,
        &mut sanitizer,
        existing.and_then(|row| row.summary.as_deref()),
        texts.summary,
    )?;
    let version = clean_link_text(
        (input.version, "version", key),
        &mut sanitizer,
        (
            existing.and_then(|row| row.link_version.as_deref()),
            texts.link_detail,
        ),
    )?;
    let status = clean_link_text(
        (input.status, "status", key),
        &mut sanitizer,
        (
            existing.and_then(|row| row.link_status.as_deref()),
            texts.link_detail,
        ),
    )?;
    let (audience, audience_people) = encode_audience(audience)?;
    Ok(CleanedLinkInput {
        fields: CleanedLinkFields {
            address: input.address.into(),
            source,
            source_kind,
            title,
            summary,
            role: input.role.map(|role| role.as_str().to_owned()),
            version,
            status,
            status_at: input.status_at.map(stored_time).transpose().map_err(|_| {
                AgentFileError::Text {
                    field: "status_at",
                    error: AgentFileTextError::InvalidTimestamp,
                }
            })?,
            audience,
            audience_people,
        },
        removed: sanitizer.into_removals(),
    })
}

fn clean_link_byte_fields(
    input: &NewAgentFileLink,
    existing: Option<&agent_file::Model>,
    texts: &TextSettings,
    key: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<(Option<String>, Option<String>), AgentFileError> {
    check_bytes_changed(
        input.address.as_str(),
        existing.and_then(|row| row.link_address.as_deref()),
        texts.link_address,
    )
    .map_err(|over| AgentFileError::Text {
        field: "address",
        error: AgentFileTextError::TooManyBytes(over),
    })?;
    let source = clean_link_text(
        (input.source.clone(), "source", key),
        sanitizer,
        (
            existing.and_then(|row| row.link_source.as_deref()),
            texts.link_detail,
        ),
    )?;
    let source_kind = clean_link_text(
        (input.source_kind.clone(), "source_kind", key),
        sanitizer,
        (
            existing.and_then(|row| row.link_source_kind.as_deref()),
            texts.link_detail,
        ),
    )?;
    Ok((source, source_kind))
}

fn clean_audience(
    mut audience: Option<LinkAudience>,
    most_people: usize,
    key: &str,
    sanitizer: &mut TextSanitizer,
) -> Result<Option<LinkAudience>, AgentFileError> {
    let Some(ref mut value) = audience else {
        return Ok(None);
    };
    if let LinkAudience::People { people } = value {
        if people.len() > most_people {
            return Err(AgentFileError::Text {
                field: "audience",
                error: AgentFileTextError::TooManyPeople(most_people),
            });
        }
        let location = format!("{key}'s audience");
        for person in people {
            sanitizer.clean(person, &location);
        }
    }
    value.validate().map_err(|error| AgentFileError::Text {
        field: "audience",
        error,
    })?;
    Ok(audience)
}

fn clean_link_text(
    (value, field, key): (Option<LinkText>, &'static str, &str),
    sanitizer: &mut TextSanitizer,
    (stored, limit): (Option<&str>, usize),
) -> Result<Option<String>, AgentFileError> {
    let mut text = value.map(String::from);
    sanitizer.clean_optional(&mut text, &format!("{key}'s {field}"));
    let cleaned = text
        .map(LinkText::try_from)
        .transpose()
        .map(|text| text.map(String::from))
        .map_err(|error| AgentFileError::Text { field, error })?;
    if let Some(value) = cleaned.as_deref() {
        check_bytes_changed(value, stored, limit).map_err(|over| AgentFileError::Text {
            field,
            error: AgentFileTextError::TooManyBytes(over),
        })?;
    }
    Ok(cleaned)
}

fn clean_link_summary(
    value: Option<AgentFileSummary>,
    key: &str,
    sanitizer: &mut TextSanitizer,
    stored: Option<&str>,
    limit: usize,
) -> Result<Option<String>, AgentFileError> {
    let mut summary = value.map(String::from);
    sanitizer.clean_optional(&mut summary, &format!("{key}'s summary"));
    let cleaned = summary
        .map(AgentFileSummary::try_from)
        .transpose()
        .map(|summary| summary.map(String::from))
        .map_err(|error| AgentFileError::Text {
            field: "summary",
            error,
        })?;
    if let Some(value) = cleaned.as_deref() {
        check_changed(value, stored, limit).map_err(|over| AgentFileError::Text {
            field: "summary",
            error: AgentFileTextError::TooManyCharacters(over),
        })?;
    }
    Ok(cleaned)
}

fn encode_audience(
    audience: Option<LinkAudience>,
) -> Result<(Option<String>, Option<Value>), AgentFileError> {
    Ok(match audience {
        None => (None, None),
        Some(LinkAudience::Space) => (Some("space".to_owned()), None),
        Some(LinkAudience::Org) => (Some("org".to_owned()), None),
        Some(LinkAudience::Restricted) => (Some("restricted".to_owned()), None),
        Some(LinkAudience::Unknown) => (Some("unknown".to_owned()), None),
        Some(LinkAudience::People { people }) => (
            Some("people".to_owned()),
            Some(serde_json::to_value(people).map_err(anyhow::Error::from)?),
        ),
    })
}

async fn persist_link(
    tx: &DatabaseTransaction,
    existing: Option<agent_file::Model>,
    mut persist: LinkPersist,
) -> Result<(agent_file::Model, bool), DbErr> {
    let repo = AgentFileRepository::builder().connection(tx).build();
    let capture = persist.capture.take();
    if let Some(row) = existing {
        let mut active = row.into_active_model();
        apply_link_fields(&mut active, persist, capture);
        return Ok((repo.update(active).await?, false));
    }
    let link_token = persist
        .link_token
        .take()
        .ok_or_else(|| DbErr::Custom("Missing link token for new file link".into()))?;
    let mut active = agent_file::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(persist.tenant_id),
        space_id: Set(persist.space_id),
        task_id: Set(Some(persist.task_id)),
        goal_id: Set(None),
        check_id: Set(None),
        check_name: Set(None),
        number: Set(persist.number),
        link_token: Set(link_token),
        file_name: Set(None),
        created_at: Set(persist.now),
        latest_version: Set(None),
        link_address: Set(Some(persist.fields.address.clone())),
        link_capture_version_id: Set(None),
        link_capture_at: Set(None),
        ..Default::default()
    };
    apply_link_fields(&mut active, persist, capture);
    Ok((repo.insert(active).await?, true))
}

fn apply_link_fields(
    active: &mut agent_file::ActiveModel,
    persist: LinkPersist,
    capture: Option<(Uuid, DateTimeWithTimeZone)>,
) {
    let fields = persist.fields;
    active.agent_id = Set(Some(persist.agent_id));
    active.recorded_for_person_id = Set(Some(persist.sponsor_id));
    active.completed_at = Set(Some(persist.now));
    active.summary = Set(fields.summary);
    active.role = Set(fields.role);
    active.link_source = Set(fields.source);
    active.link_source_kind = Set(fields.source_kind);
    active.link_title = Set(fields.title);
    active.link_version = Set(fields.version);
    active.link_status = Set(fields.status);
    active.link_status_at = Set(fields.status_at);
    active.link_audience = Set(fields.audience);
    active.link_audience_people = Set(fields.audience_people);
    if let Some((version_id, taken_at)) = capture {
        active.link_capture_version_id = Set(Some(version_id));
        active.link_capture_at = Set(Some(taken_at));
    }
}

struct LinkOutcomeContext {
    task_title: String,
    removed: Vec<String>,
    created: bool,
}

async fn next_or_existing_number(
    transaction: &DatabaseTransaction,
    existing: Option<&agent_file::Model>,
    space_id: Uuid,
) -> Result<i64, DbErr> {
    if let Some(row) = existing {
        return Ok(row.number);
    }
    SpaceRepository::builder()
        .connection(transaction)
        .build()
        .take_number(&space_id.to_string(), space::Column::NextAgentFileNumber)
        .await
}

async fn build_link_outcome(
    transaction: &DatabaseTransaction,
    settings: &crate::LibrarySettings,
    caller: &Caller,
    row: agent_file::Model,
    context: LinkOutcomeContext,
) -> Result<AgentFileLinkOutcome, AgentFileError> {
    let names = agent_names_for_caller(transaction, &[row.space_id], caller).await?;
    let people = file_person_names(transaction, &caller.tenant_id, from_ref(&row), []).await?;
    let reports = LinkReports::load(transaction, from_ref(&row)).await?;
    let id = row.id;
    let omitted = omitted_fields(&row);
    let version_prompt = row.link_version.is_none().then_some(VERSION_PROMPT);
    let mut file = AgentFile::from_row(row, None, &names, &people, settings)?;
    reports.mark(id, &mut file);
    Ok(AgentFileLinkOutcome {
        file,
        task_title: context.task_title,
        omitted,
        version_prompt,
        removed: context.removed,
        created: context.created,
    })
}

fn omitted_fields(row: &agent_file::Model) -> Vec<&'static str> {
    let mut omitted = Vec::new();
    if row.link_source.is_none() {
        omitted.push("source");
    }
    if row.link_source_kind.is_none() {
        omitted.push("source_kind");
    }
    if row.link_title.is_none() {
        omitted.push("title");
    }
    if row.summary.is_none() {
        omitted.push("summary");
    }
    if row.role.is_none() {
        omitted.push("role");
    }
    if row.link_version.is_none() {
        omitted.push("version");
    }
    if row.link_status.is_none() {
        omitted.push("status");
    }
    if row.link_status_at.is_none() {
        omitted.push("status_at");
    }
    if row.link_audience.is_none() {
        omitted.push("audience");
    }
    omitted
}
