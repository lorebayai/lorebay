use std::collections::{BTreeMap, HashMap, HashSet};
use std::slice::from_ref;

use chrono::{DateTime, FixedOffset};
use lorebay_storage::{Scope, covering_tombstones};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use serde::Serialize;
use serde_json::json;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_file_links::LinkCapture;
use super::agent_file_stores::{file_scopes, unknown_file, version_scopes};
use super::agent_files::{agent_file_refs, check_attachment_access, file_person_names};
use super::agent_names::agent_names_for_caller;
use super::file_scan::classify_file_kind;
use super::key::{ItemRef, KeyKind, format_key};
use super::people::names_and_former;
use super::request_arrivals::NewArrival;
use super::space_access::{AuthorizedSpace, READ_ROLES, check_space};
use super::space_files::{FileVisibility, file_history, file_summary, mark_former};
use super::stored::{require_stored_id, stored_time, wire_time};
use super::turned_down::TurnedDown;
use super::{AgentFile, AgentFileError, FileAt, FileTaskIdentity, SpaceFileSummary, SpaceIdentity};
use crate::entity::{
    space_agent_file as agent_file, space_agent_file_version as version, space_task,
};
use crate::events::tombstone_read_error;
use crate::operation::{OperationAccess, OperationHandle};
use crate::repository::{
    AgentArrivalRepository, AgentFileReportRepository, AgentFileRepository,
    AgentFileVersionRepository, TaskRepository,
};
use crate::{CallTarget, Caller, LibraryState, Refs, Write, WriteOperation};

/// One person's report that a link record could not be opened.
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LinkReport {
    pub person_id: String,
    pub name: String,
    #[builder(default = false)]
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub former: bool,
    pub reported_at: i64,
}

/// Result of recording, withdrawing, or replaying a broken-link report.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct LinkReportOutcome {
    pub file: SpaceFileSummary,
    pub task: Option<FileTaskIdentity>,
}

/// Active broken-link reports and live evidence copies loaded in one batch per tenant.
#[derive(Default)]
pub(super) struct LinkReports {
    by_file: HashMap<Uuid, Vec<LinkReport>>,
    captures: HashMap<Uuid, LinkCapture>,
    capture_versions: HashMap<Uuid, version::Model>,
}

impl LinkReports {
    pub(super) async fn load(
        tx: &impl ConnectionTrait,
        files: &[agent_file::Model],
    ) -> Result<Self, DbErr> {
        let by_file = load_reports_by_file(tx, files).await?;
        let (captures, capture_versions) = load_captures_by_file(tx, files).await?;
        Ok(Self {
            by_file,
            captures,
            capture_versions,
        })
    }

    pub(super) fn mark(&self, file_id: Uuid, file: &mut AgentFile) {
        let Some(link) = &mut file.link else {
            return;
        };
        if let Some(reports) = self.by_file.get(&file_id) {
            link.reports.clone_from(reports);
        }
        if let Some(capture) = self.captures.get(&file_id) {
            link.capture = Some(capture.clone());
        }
    }

    pub(super) fn capture_version(&self, file_id: Uuid) -> Option<&version::Model> {
        self.capture_versions.get(&file_id)
    }
}

async fn load_reports_by_file(
    tx: &impl ConnectionTrait,
    files: &[agent_file::Model],
) -> Result<HashMap<Uuid, Vec<LinkReport>>, DbErr> {
    let mut by_tenant: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for file in files {
        if file.link_address.is_some() {
            by_tenant.entry(file.tenant_id).or_default().push(file.id);
        }
    }
    if by_tenant.is_empty() {
        return Ok(HashMap::new());
    }
    let repo = AgentFileReportRepository::builder().connection(tx).build();
    let mut by_file: HashMap<Uuid, Vec<LinkReport>> = HashMap::new();
    for (tenant_id, ids) in by_tenant {
        let rows = repo.for_files(tenant_id, &ids).await?;
        if rows.is_empty() {
            continue;
        }
        let people_ids: Vec<String> = rows
            .iter()
            .map(|row| row.person_id.to_string())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let (names, former) = names_and_former(tx, &tenant_id.to_string(), &people_ids).await?;
        for row in rows {
            let person_id = row.person_id.to_string();
            let name = names
                .get(&person_id)
                .cloned()
                .unwrap_or_else(|| "a former member".to_owned());
            let is_former = former.contains(&person_id);
            by_file.entry(row.file_id).or_default().push(
                LinkReport::builder()
                    .person_id(person_id)
                    .name(name)
                    .former(is_former)
                    .reported_at(wire_time(row.created_at))
                    .build(),
            );
        }
    }
    Ok(by_file)
}

type CaptureEntry = (Uuid, Uuid, DateTime<FixedOffset>);

async fn load_captures_by_file(
    tx: &impl ConnectionTrait,
    files: &[agent_file::Model],
) -> Result<(HashMap<Uuid, LinkCapture>, HashMap<Uuid, version::Model>), DbErr> {
    let mut by_tenant: BTreeMap<Uuid, Vec<CaptureEntry>> = BTreeMap::new();
    for file in files {
        if file.link_address.is_some()
            && let (Some(version_id), Some(taken_at)) =
                (file.link_capture_version_id, file.link_capture_at)
        {
            by_tenant
                .entry(file.tenant_id)
                .or_default()
                .push((file.id, version_id, taken_at));
        }
    }
    if by_tenant.is_empty() {
        return Ok((HashMap::new(), HashMap::new()));
    }
    let mut captures = HashMap::new();
    let mut capture_versions = HashMap::new();
    for (tenant_id, entries) in by_tenant {
        collect_tenant_captures(
            tx,
            tenant_id,
            &entries,
            &mut captures,
            &mut capture_versions,
        )
        .await?;
    }
    Ok((captures, capture_versions))
}

async fn collect_tenant_captures(
    tx: &impl ConnectionTrait,
    tenant_id: Uuid,
    entries: &[CaptureEntry],
    captures: &mut HashMap<Uuid, LinkCapture>,
    capture_versions: &mut HashMap<Uuid, version::Model>,
) -> Result<(), DbErr> {
    let version_ids: Vec<Uuid> = entries.iter().map(|(_, vid, _)| *vid).collect();
    let versions = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .live_in_tenant(tenant_id, &version_ids)
        .await?;
    if versions.is_empty() {
        return Ok(());
    }
    let covered = FileVisibility::load_covered(
        tx,
        versions
            .iter()
            .flat_map(version_scopes)
            .collect::<HashSet<_>>(),
    )
    .await?;
    let parent_ids: Vec<Uuid> = versions.iter().map(|row| row.file_id).collect();
    let parents: HashMap<Uuid, agent_file::Model> = AgentFileRepository::builder()
        .connection(tx)
        .build()
        .in_tenant(tenant_id, &parent_ids)
        .await?
        .into_iter()
        .map(|row| (row.id, row))
        .collect();
    let versions_by_id: HashMap<Uuid, version::Model> =
        versions.into_iter().map(|row| (row.id, row)).collect();
    for &(link_id, ver_id, taken_at) in entries {
        if let Some((capture, version)) =
            build_capture_entry(&versions_by_id, &parents, &covered, (ver_id, taken_at))
        {
            captures.insert(link_id, capture);
            capture_versions.insert(link_id, version);
        }
    }
    Ok(())
}

fn build_capture_entry(
    versions_by_id: &HashMap<Uuid, version::Model>,
    parents: &HashMap<Uuid, agent_file::Model>,
    covered: &HashMap<Scope, (&'static str, DateTime<FixedOffset>)>,
    (ver_id, taken_at): (Uuid, DateTime<FixedOffset>),
) -> Option<(LinkCapture, version::Model)> {
    let version = versions_by_id.get(&ver_id)?;
    let parent = parents.get(&version.file_id)?;
    if FileVisibility::tombstone_at(parent, Some(version), covered).is_some() {
        return None;
    }
    let name = parent.file_name.clone()?;
    let number = version
        .version_number
        .and_then(|n| u64::try_from(n).ok())
        .filter(|n| *n > 0)?;
    let capture = LinkCapture::builder()
        .file_id(parent.id.to_string())
        .key(format_key(KeyKind::File, parent.number))
        .name(name.clone())
        .kind(classify_file_kind(&name).to_owned())
        .version(number)
        .taken_at(wire_time(taken_at))
        .build();
    Some((capture, version.clone()))
}

/// Records that the calling person cannot open a link record.
pub async fn report_file_link(
    write: &mut Write<'_>,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<LinkReportOutcome, AgentFileError> {
    caller.person()?;
    let reporter_id = require_stored_id(caller.person_id())?;
    write
        .begin_operation(
            caller,
            WriteOperation::ReportFile,
            CallTarget::Space(at.space),
        )
        .await??;
    let space = check_space(write.access(), caller, at.space, READ_ROLES)
        .await
        .map_err(|error| unknown_file(error.into()))?;
    let identity = active_space_identity(&space);
    let (file, task) = lock_live_file(write.transaction(), (caller, &space), at.file).await?;
    if file.link_address.is_none() {
        return Err(AgentFileError::NotLinkFile);
    }
    let task = task.ok_or(AgentFileError::NotLinkFile)?;
    let now = stored_time(write.now_millis()?)?;
    let inserted = AgentFileReportRepository::builder()
        .connection(write.transaction())
        .build()
        .insert_if_absent((file.tenant_id, file.space_id), (file.id, reporter_id), now)
        .await?;
    if inserted {
        if let Some(agent_id) = file.agent_id {
            write.queue_arrival(
                file.tenant_id,
                NewArrival::link_reported(
                    (file.space_id, agent_id),
                    task.id,
                    file.id,
                    reporter_id,
                    now,
                ),
            );
        }
        record_link_report_event(write, caller, WriteOperation::ReportFile, &file, &task);
    } else {
        write.finish_without_record();
    }
    let tx = write.transaction();
    let state = write.state();
    hydrate_report_outcome(state, tx, caller, (file, Some(task), identity)).await
}

/// Withdraws the calling person's report that a link record could not be opened.
pub async fn withdraw_file_report(
    write: &mut Write<'_>,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<LinkReportOutcome, AgentFileError> {
    caller.person()?;
    let reporter_id = require_stored_id(caller.person_id())?;
    write
        .begin_operation(
            caller,
            WriteOperation::WithdrawReport,
            CallTarget::Space(at.space),
        )
        .await??;
    let space = check_space(write.access(), caller, at.space, READ_ROLES)
        .await
        .map_err(|error| unknown_file(error.into()))?;
    let identity = active_space_identity(&space);
    let (file, task) = lock_live_file(write.transaction(), (caller, &space), at.file).await?;
    if file.link_address.is_none() {
        write.finish_without_record();
        return hydrate_report_outcome(
            write.state(),
            write.transaction(),
            caller,
            (file, task, identity),
        )
        .await;
    }
    let task = task.ok_or(AgentFileError::NotFound)?;
    if delete_report_and_arrival(write, &file, reporter_id).await? {
        record_link_report_event(write, caller, WriteOperation::WithdrawReport, &file, &task);
    } else {
        write.finish_without_record();
    }
    hydrate_report_outcome(
        write.state(),
        write.transaction(),
        caller,
        (file, Some(task), identity),
    )
    .await
}

fn active_space_identity(space: &AuthorizedSpace) -> SpaceIdentity {
    SpaceIdentity::builder()
        .id(space.space.id.to_string())
        .slug(space.slug.clone())
        .name(space.space.name.clone())
        .state(space.space.state.clone())
        .build()
}

async fn delete_report_and_arrival(
    write: &mut Write<'_>,
    file: &agent_file::Model,
    reporter_id: Uuid,
) -> Result<bool, DbErr> {
    let deleted = AgentFileReportRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_one(file.tenant_id, file.id, reporter_id)
        .await?;
    if deleted && let Some(agent_id) = file.agent_id {
        AgentArrivalRepository::builder()
            .connection(write.transaction())
            .build()
            .delete_unacknowledged_link_reports(
                file.tenant_id,
                agent_id,
                file.id,
                Some(reporter_id),
            )
            .await?;
    }
    Ok(deleted)
}

/// Reads the current file state for idempotent replay of `ReportFile` or `WithdrawReport`.
pub async fn read_reported_link(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
    at: FileAt<'_>,
) -> Result<LinkReportOutcome, AgentFileError> {
    caller.person()?;
    state
        .run_read(
            caller,
            operation,
            CallTarget::Space(at.space),
            async |handle| {
                let (file, task, identity) = load_live_file_for_read(handle, caller, at).await?;
                if operation == WriteOperation::ReportFile && file.link_address.is_none() {
                    return Err(AgentFileError::NotLinkFile);
                }
                hydrate_report_outcome(state, handle.transaction(), caller, (file, task, identity))
                    .await
            },
        )
        .await
}

async fn load_live_file_for_read(
    handle: OperationHandle<'_>,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<(agent_file::Model, Option<space_task::Model>, SpaceIdentity), AgentFileError> {
    let space = check_space(OperationAccess::Read(handle), caller, at.space, READ_ROLES)
        .await
        .map_err(|error| unknown_file(error.into()))?;
    let identity = space.identity(handle).await?;
    let item = ItemRef::parse(KeyKind::File, at.file);
    let tx = handle.transaction();
    let files = AgentFileRepository::builder().connection(tx).build();
    let file = files
        .in_space(&space.space.id.to_string(), item)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_attachment_access(&files, (caller, space.role), &file).await?;
    ensure_not_tombstoned(tx, &file).await?;
    let task = match file.task_id {
        Some(task_id) => {
            TaskRepository::builder()
                .connection(tx)
                .build()
                .by_id(&task_id.to_string())
                .await?
        }
        None => None,
    };
    Ok((file, task, identity))
}

async fn lock_live_file(
    tx: &DatabaseTransaction,
    (caller, space): (&Caller, &AuthorizedSpace),
    file_ref: &str,
) -> Result<(agent_file::Model, Option<space_task::Model>), AgentFileError> {
    let item = ItemRef::parse(KeyKind::File, file_ref);
    let files = AgentFileRepository::builder().connection(tx).build();
    let found = files
        .in_space(&space.space.id.to_string(), item)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    // Lock `space_task` before `space_agent_file` to match `link_agent_file` and arrival flushing.
    let task = if let Some(task_id) = found.task_id {
        let mut locked = TaskRepository::builder()
            .connection(tx)
            .build()
            .share_ids(&[task_id])
            .await?;
        Some(locked.pop().ok_or(AgentFileError::NotFound)?)
    } else {
        None
    };
    let file = files
        .lock_by_id(found.id)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_attachment_access(&files, (caller, space.role), &file).await?;
    ensure_not_tombstoned(tx, &file).await?;
    Ok((file, task))
}

async fn ensure_not_tombstoned(
    tx: &DatabaseTransaction,
    file: &agent_file::Model,
) -> Result<(), AgentFileError> {
    let tombstones = covering_tombstones(tx, &file_scopes(file.tenant_id, file))
        .await
        .map_err(tombstone_read_error)?;
    if !tombstones.is_empty() {
        return Err(AgentFileError::NotFound);
    }
    Ok(())
}

fn file_report_refs(file: &agent_file::Model) -> Refs {
    let mut refs = agent_file_refs(file);
    if let Some(record) = &mut refs.record {
        record.key = Some(format_key(KeyKind::File, file.number));
        record.token = Some(file.link_token.clone());
    }
    refs
}

fn record_link_report_event(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    file: &agent_file::Model,
    task: &space_task::Model,
) {
    let file_key = format_key(KeyKind::File, file.number);
    let task_key = format_key(KeyKind::Task, task.number);
    let mut metadata = BTreeMap::from([
        ("file_key".into(), json!(file_key)),
        ("task_key".into(), json!(task_key)),
    ]);
    if let Some(agent_id) = file.agent_id {
        metadata.insert("agent".into(), json!(agent_id.to_string()));
    }
    if operation == WriteOperation::ReportFile
        && let Some(sponsor_id) = file.recorded_for_person_id
    {
        metadata.insert("recipients".into(), json!([sponsor_id]));
    }
    write.record_metadata(
        operation,
        &caller.tenant_id,
        vec![file_report_refs(file)],
        metadata,
    );
}

async fn hydrate_report_outcome(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    (file, task, identity): (agent_file::Model, Option<space_task::Model>, SpaceIdentity),
) -> Result<LinkReportOutcome, AgentFileError> {
    let versions = FileVisibility::load(tx, from_ref(&file)).await?;
    if !versions.visible(&file) {
        return Err(AgentFileError::NotFound);
    }
    let version = versions.version(file.id);
    let people = file_person_names(tx, &caller.tenant_id, from_ref(&file), version).await?;
    let names = agent_names_for_caller(tx, &[file.space_id], caller).await?;
    let turned_down = TurnedDown::load(tx, from_ref(&file)).await?;
    let reports = LinkReports::load(tx, from_ref(&file)).await?;
    let shown = version.map_or(file.agent_id, |row| row.agent_id);
    let (_, mark, former) = file_history(state, tx, (&file, shown), &names).await?;
    let id = file.id;
    let (mut summary, task_identity) = match task {
        Some(task) => {
            let summary = file_summary(
                file,
                version,
                task.number,
                (&names, &people),
                state.settings(),
            )?;
            let task_identity = FileTaskIdentity::from_model(task, state.settings());
            (summary, Some(task_identity))
        }
        None => {
            let name = file
                .check_name
                .clone()
                .or_else(|| file.file_name.clone())
                .ok_or_else(|| DbErr::Type("Missing check file name".into()))?;
            let kind = classify_file_kind(&name).to_owned();
            let summary = SpaceFileSummary {
                space: None,
                name: name.clone(),
                title: name,
                kind,
                file: AgentFile::from_row(file, version, &names, &people, state.settings())?,
            };
            (summary, None)
        }
    };
    summary.space = Some(identity);
    turned_down.mark(id, &mut summary.file);
    reports.mark(id, &mut summary.file);
    summary.file.agent_mark = mark;
    mark_former(&mut summary.file, &former);
    Ok(LinkReportOutcome::builder()
        .file(summary)
        .task(task_identity)
        .build())
}
