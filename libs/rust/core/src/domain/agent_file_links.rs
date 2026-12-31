use std::slice::from_ref;

use chrono::DateTime;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::{DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use typed_builder::TypedBuilder;
use url::Url;
use uuid::Uuid;

use super::agent_file_reports::{LinkReport, LinkReports};
use super::agent_file_stores::unknown_file;
use super::agent_files::{agent_file_refs, file_person_names, record_file_work};
use super::agent_names::agent_names_for_caller;
use super::key::{KeyKind, format_key};
use super::short_links::{LinkKind, reserve_link_token};
use super::space_access::{READ_ROLES, SpaceAccessError, check_space};
use super::stored::{require_stored_id, stored_time};
use super::task_access::{TaskAction, check_task};
use super::turned_down::TurnedDown;
use super::{
    AGENT_FILE_NAME_MAX_BYTES, AgentFile, AgentFileError, AgentFileSummary, AgentFileTextError,
    LinkRole, TaskTarget,
};
use crate::entity::{space, space_agent_file as agent_file, space_task};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentArrivalRepository, AgentFileReportRepository, AgentFileRepository, SpaceRepository,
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
    input: NewAgentFileLink,
    now: i64,
) -> Result<(agent_file::Model, bool, Vec<String>), AgentFileError> {
    let existing = AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .by_task_and_link_address(task.id, input.address.as_str())
        .await?;
    // Reserve before next_or_existing_number locks space to keep short_link -> space lock order.
    let link_token = reserve_if_new(write, existing.is_none()).await?;
    let number =
        next_or_existing_number(write.transaction(), existing.as_ref(), task.space_id).await?;
    let most = write.state().settings().core.files.link_people;
    let texts = write.state().settings().core.texts.clone();
    let cleaned = clean_link_input(
        input,
        &format_key(KeyKind::File, number),
        most,
        existing.as_ref(),
        &texts,
    )?;
    let previous_agent_id = existing.as_ref().and_then(|row| row.agent_id);
    let repo = AgentFileRepository::builder()
        .connection(write.transaction())
        .build();
    let (row, created) = persist_link(
        &repo,
        existing,
        LinkPersist {
            tenant_id: task.tenant_id,
            space_id: task.space_id,
            task_id: task.id,
            agent_id,
            sponsor_id,
            number,
            link_token,
            now: stored_time(now)?,
            fields: cleaned.fields,
        },
    )
    .await?;
    // Clear after persist_link locks `space_agent_file` so lock order matches report/withdraw.
    if !created {
        clear_reports_for_link(write, task.tenant_id, previous_agent_id, row.id).await?;
    }
    Ok((row, created, cleaned.removed))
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
                let reports = LinkReports::load(handle.transaction(), from_ref(&row)).await?;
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
                reports.mark(id, &mut outcome.file);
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
    repo: &AgentFileRepository<'_, DatabaseTransaction>,
    existing: Option<agent_file::Model>,
    persist: LinkPersist,
) -> Result<(agent_file::Model, bool), DbErr> {
    let fields = persist.fields;
    if let Some(row) = existing {
        let mut active = row.into_active_model();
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
        return Ok((repo.update(active).await?, false));
    }
    let link_token = persist
        .link_token
        .ok_or_else(|| DbErr::Custom("Missing link token for new file link".into()))?;
    let active = agent_file::ActiveModel {
        id: Set(Uuid::now_v7()),
        tenant_id: Set(persist.tenant_id),
        space_id: Set(persist.space_id),
        task_id: Set(Some(persist.task_id)),
        goal_id: Set(None),
        check_id: Set(None),
        check_name: Set(None),
        agent_id: Set(Some(persist.agent_id)),
        recorded_for_person_id: Set(Some(persist.sponsor_id)),
        number: Set(persist.number),
        link_token: Set(link_token),
        file_name: Set(None),
        summary: Set(fields.summary),
        role: Set(fields.role),
        created_at: Set(persist.now),
        completed_at: Set(Some(persist.now)),
        latest_version: Set(None),
        link_address: Set(Some(fields.address)),
        link_source: Set(fields.source),
        link_source_kind: Set(fields.source_kind),
        link_title: Set(fields.title),
        link_version: Set(fields.version),
        link_status: Set(fields.status),
        link_status_at: Set(fields.status_at),
        link_audience: Set(fields.audience),
        link_audience_people: Set(fields.audience_people),
        ..Default::default()
    };
    Ok((repo.insert(active).await?, true))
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
    let omitted = omitted_fields(&row);
    let version_prompt = row.link_version.is_none().then_some(VERSION_PROMPT);
    let file = AgentFile::from_row(row, None, &names, &people, settings)?;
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
