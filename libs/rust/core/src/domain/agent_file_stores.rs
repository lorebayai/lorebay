use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::ops::Range;
use std::slice::from_ref;
use std::str;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, FixedOffset, Utc};
use futures_util::{FutureExt, StreamExt, TryStreamExt, future::BoxFuture, stream};
use lorebay_http::SERVER_FEATURE_UNSUPPORTED;
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};
use lorebay_messages::{Catalogs, Value as MessageValue, message};
use lorebay_problem::Problem;
use lorebay_renderer::{PreviewKind, RenditionKind};
use lorebay_storage::{
    ByteStream, ErasureCause, FRAME_LEN, KeyRange, Location, LocationOwner, ObjectHeader,
    ObjectKind, Part, PartBounds, PurgeClass, PurgeFunction, PurgeRequest, PurgeStep, Root, Scope,
    ScopeChain, ScopeKey, ScopeKind, SealedPart, StorageError, Upload, covering_tombstones,
    lock_scope_for_publish, open, open_range, record_bytes, record_bytes_many, seal, seal_part,
    sealed_len, take_bytes, write as write_blob,
};
use lorebay_types::{Clock, Secret, Sha256, TextHiddenRun};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_files::{SCAN_UNFINISHED_CODE, SECRET_FOUND_CODE};
use super::agent_files::{
    agent_file_refs, completed, insert_registration, path_file, record_file_work, replayed,
};
use super::file_gone::{erased_values, gone_code, gone_line, pick_tombstone};
use super::file_scan::{self, PlainTextBuffer};
use super::id::encode_task_id;
use super::key::{ItemRef, KeyKind, format_key};
use super::pins::purge_file_version_pins;
use super::previews::queue_rendition_bytes;
use super::previews::{MAX_JOB_ATTEMPTS, pending_job, rendition_name};
use super::request_decide::database_now;
use super::space_access::{READ_ROLES, SpaceAccessError, WRITE_ROLES, check_space, tenant_space};
use super::space_files::{ErasedFileVersion, FileDetailBody, file_detail, space_file_at};
use super::space_state::{SpaceEntry, open_locked_space, open_space};
use super::storage_events::{PurgeEvents, StorageSettlement, ended_store_refs};
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::task_access::{TaskAccessError, TaskAction, check_file_report, check_task};
use super::tenants::lock_live_job_tenant;
use super::time::now_millis;
use super::turned_down::TurnedDown;
use super::upload_address::upload_key;
use crate::entity::{space_agent_file as file, space_agent_file_version as version, space_task};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileRepository, AgentFileVersionRepository, DeliverableTombstone, RESULT_BATCH,
    RenderJobRepository, SpaceRepository, TaskRepository, TaskResultDeliverableRepository,
    TenantRepository, active_space_holds,
};
use crate::{
    ActorChannel, AgentFileCompleted, AgentFileError, CallTarget, Caller, CallerError,
    Entitlements, EventLog, FileStreams, FileVersionState, LibraryState, NewAgentFile,
    OperationHandle, PART_MIN_SIZE, PersonSignInLookup, STALE_PLAN_RERUNS, Settings, StorageOrigin,
    TargetKind, TaskTarget, UPLOADS_SURFACE, Write, WriteOperation, lock_tenant_for_write,
    messages,
};

// Until publication, version erasure relies on the prepared text's bytes row.

#[derive(Clone, Debug)]
pub enum ByteRange {
    From(u64),
    FromTo(u64, u64),
    Suffix(u64),
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileDownload {
    pub download: String,
    /// Present only when the work that made the file was declined or canceled.
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<FileVersionState>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileAt<'a> {
    pub space: &'a str,
    pub file: &'a str,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NewAgentFileStore {
    pub file: NewAgentFile,
    pub size: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StorePart<'a> {
    pub at: FileAt<'a>,
    pub store: &'a str,
    pub offset: u64,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StoreReport<'a> {
    pub at: Option<FileAt<'a>>,
    pub store: &'a str,
    pub sent: u64,
}

/// A report whose object is finished, ready for `complete_agent_file`.
#[derive(Clone, Debug)]
pub struct PreparedReport<'a> {
    report: StoreReport<'a>,
    reported_at: i64,
    content: Option<PreparedVersion>,
    attempt_id: Option<Uuid>,
}

#[derive(Clone, Copy, Debug)]
pub(super) enum ExtractFence {
    Attempt(Uuid),
    Lapsed,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileRead {
    #[serde(flatten)]
    pub detail: FileDetailBody,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hidden_runs: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_cut: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<String>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FileContentRead<'a> {
    pub space: &'a str,
    pub key: &'a str,
    pub range: Option<ByteRange>,
    pub version: Option<i64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileStore {
    pub id: String,
    pub key: String,
    pub short_link: Option<String>,
    pub file_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<u64>,
    #[serde(skip_serializing)]
    pub space_id: String,
    #[serde(skip_serializing)]
    pub namespace_id: String,
    #[serde(skip_serializing)]
    pub task_id: Secret<String>,
    pub upload: String,
    pub state: &'static str,
    pub declared_size: u64,
    pub received: u64,
    pub expires_at: i64,
    pub task_title: String,
    #[builder(default = Vec::new())]
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
}

/// A started file as it stands.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "AgentFileCompleted carries optional link metadata beside open store state"
)]
pub enum StartedAgentFile {
    Completed(AgentFileCompleted),
    Open(AgentFileStore),
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct StoreProgress {
    pub space_id: String,
    pub file_id: String,
    pub store_id: String,
    pub received: u64,
}

impl StoreProgress {
    fn from_row(row: &version::Model, received: u64) -> Self {
        Self {
            space_id: row.space_id.to_string(),
            file_id: row.file_id.to_string(),
            store_id: row.id.to_string(),
            received,
        }
    }
}

#[derive(TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileContent {
    pub file_name: String,
    pub size: u64,
    pub range: Option<Range<u64>>,
    pub bytes: ByteStream<'static>,
}

pub struct EndAbandonedStoresJob {
    clock: Arc<dyn Clock>,
}

impl ByteRange {
    pub(super) fn resolve(self, size: u64) -> Option<Range<u64>> {
        let (start, end) = match self {
            Self::From(start) => (start, size),
            Self::FromTo(start, end) => (start, end.saturating_add(1).min(size)),
            Self::Suffix(length) => (size.saturating_sub(length), size),
        };
        (start < end && start < size).then_some(start..end)
    }
}

impl Debug for AgentFileContent {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AgentFileContent")
            .field("file_name", &self.file_name)
            .field("size", &self.size)
            .field("range", &self.range)
            .finish_non_exhaustive()
    }
}

impl EndAbandonedStoresJob {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { clock }
    }
}

impl Job for EndAbandonedStoresJob {
    fn key(&self) -> &str {
        "core.end_abandoned_stores"
    }
    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }
    fn mode(&self) -> RunMode {
        RunMode::ClaimsRows
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, anyhow::Result<()>> {
        let tick = context.clone();
        let clock = self.clock.clone();
        Box::pin(every(context, context.clean_up_every(), async move || {
            let context = tick.clone();
            let clock = clock.clone();
            let state = context
                .parts()
                .get::<LibraryState>()
                .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
            let mut after = None;
            while !context.is_stopping() {
                let next = context
                    .step(state.run_write(async |write| {
                        end_abandoned_store(write, clock.now(), after).await
                    }))
                    .await?;
                let Some(id) = next else {
                    break;
                };
                after = Some(id);
            }
            Ok(())
        }))
    }
}

/// Refuses a store start without inline content when the `uploads` surface is off.
pub fn store_start_upload_refusal(state: &LibraryState, has_inline: bool) -> Option<Problem> {
    if has_inline || state.settings().released.contains(UPLOADS_SURFACE) {
        return None;
    }
    let limit = MessageValue::Size(state.settings().core.files.inline_upload);
    Some(
        Problem::builder()
            .code(SERVER_FEATURE_UNSUPPORTED)
            .detail(message!(
                messages,
                "core-server-feature-unsupported-uploads",
                limit = limit
            ))
            .build(),
    )
}

/// Begins a declared-size store; no blob call runs in the caller's write.
pub async fn start_agent_file_store(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewAgentFileStore,
) -> Result<AgentFileStore, AgentFileError> {
    let limit = write.state().settings().core.files.largest_file;
    if input.size > limit {
        return Err(AgentFileError::FileTooLarge {
            name: String::from(input.file.file_name.clone()),
            size: input.size,
            limit,
        });
    }
    write
        .begin_operation(caller, WriteOperation::RegisterAgentFile, target.into())
        .await??;
    let person_sign_in = if caller.is_agent() {
        caller.agent()?;
        None
    } else {
        Some(person_store_sign_in(caller)?)
    };
    let id = Uuid::now_v7();
    write.check_store(caller, id, input.size).await??;
    let location = Location::new(
        &streams.root,
        &Scope {
            kind: ScopeKind::Tenant,
            id: require_stored_id(&caller.tenant_id)?,
        },
        ObjectKind::Versions,
        Uuid::now_v7(),
    )?;
    let expires = SystemTime::now() + write.state().settings().core.files.unfinished_upload;
    let multipart = Multipart::new()?;
    let store = version::ActiveModel {
        id: Set(id),
        person_sign_in_id: Set(person_sign_in),
        storage_key: Set(Some(location.as_str().to_owned())),
        declared_size: Set(Some(input.size as i64)),
        received: Set(Some(0)),
        expires_at: Set(Some(DateTime::<Utc>::from(expires).fixed_offset())),
        multipart: Set(Some(
            serde_json::to_value(multipart).map_err(anyhow::Error::from)?,
        )),
        ..Default::default()
    };
    let registration = insert_registration(write, caller, target, input.file, store).await?;
    let row = &registration.version;
    check_scopes(write.transaction(), row).await?;
    record_bytes(write.transaction(), &location, PurgeClass::Hour, expires).await?;
    let mut answer = store_answer(
        write.handle(),
        caller,
        (&registration.file, row),
        write.state(),
        registration.task,
    )
    .await?;
    answer.removed = registration.removed;
    Ok(answer)
}

/// Reads a started file as the repeat of its start or report answers it: the store while it is open, then the file it became.
pub async fn read_started_agent_file(
    state: &LibraryState,
    caller: &Caller,
    file_id: &str,
) -> Result<StartedAgentFile, AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(None, file_id),
            async |handle| {
                let row = readable_started_store(handle, caller, file_id).await?;
                let parent = file_parent(handle.transaction(), row.file_id, false).await?;
                let task = TaskRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(&row.task_id.to_string())
                    .await?
                    .ok_or(AgentFileError::NotFound)?;
                if row.completed_at.is_some() {
                    return Ok(StartedAgentFile::Completed(
                        replayed(
                            handle.transaction(),
                            state.settings(),
                            caller,
                            (parent, &row),
                            (encode_task_id(task.random_id), task.title),
                        )
                        .await?,
                    ));
                }
                if row.refused_at.is_some() {
                    return Err(ended_store_error(&row, caller, &state.settings().catalogs));
                }
                if !caller.is_agent() {
                    check_file_report((state, handle), &task, caller).await?;
                    preflight_store_hold(handle, &row).await?;
                }
                part_open(&row, received(&row)?)?;
                let store = store_answer(
                    handle,
                    caller,
                    (&parent, &row),
                    state,
                    (encode_task_id(task.random_id), task.title),
                )
                .await?;
                Ok(StartedAgentFile::Open(store))
            },
        )
        .await
}

async fn readable_started_store(
    handle: OperationHandle<'_>,
    caller: &Caller,
    store: &str,
) -> Result<version::Model, AgentFileError> {
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let row = store_row(handle.transaction(), caller, store).await?;
    let roles = if caller.is_agent() {
        READ_ROLES
    } else {
        WRITE_ROLES
    };
    check_space(
        OperationAccess::Read(handle),
        caller,
        &row.space_id.to_string(),
        roles,
    )
    .await
    .map_err(|error| unknown_file(error.into()))?;
    check_store_owner(caller, &row)?;
    check_scopes(handle.transaction(), &row).await?;
    Ok(row)
}

/// The size `store` declared, for a report that brings no count of its own.
pub async fn read_agent_file_store_size(
    state: &LibraryState,
    caller: &Caller,
    store: &str,
) -> Result<u64, AgentFileError> {
    let (_, _, row) = read_store(state, caller, None, store).await?;
    stored_declared_size(&row)
}

/// Sends one aligned part; a retry after an unfinished attempt must carry the same bytes.
pub async fn put_agent_file_part(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    part: StorePart<'_>,
    mut body: ByteStream<'_>,
) -> Result<StoreProgress, AgentFileError> {
    let first = loop {
        match body.try_next().await? {
            Some(bytes) if bytes.is_empty() => {}
            chunk => break chunk,
        }
    };
    let (_, _, row) = read_store(state, caller, Some(part.at.clone()), part.store).await?;
    if !part_open(&row, part.offset)? || first.is_none() {
        return Ok(StoreProgress::from_row(&row, received(&row)?));
    }
    let multipart = multipart(&row)?;
    let declared_size = stored_declared_size(&row)?;
    let location = version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    let key = streams.keys.for_write(&scope_chain(&row)?).await?;
    let overrun = Arc::new(OnceLock::new());
    let part_size = state.settings().core.files.part_size;
    let body = stream::iter(first.map(Ok)).chain(body).boxed();
    let sealed = seal_part(
        &key,
        &location,
        &ObjectHeader::from_bytes(&multipart.header)?,
        PartBounds {
            offset: part.offset,
            object_len: declared_size,
        },
        counted(
            body,
            declared_size - part.offset.min(declared_size),
            part_size,
            overrun.clone(),
        ),
    )
    .await;
    match overrun.get() {
        Some(Overrun::Declared) => return end_oversized(state, streams, caller, &part).await,
        Some(Overrun::Part) => return Err(AgentFileError::PartTooLarge { limit: part_size }),
        None => {}
    }
    let sealed = sealed.map_err(|error| match error {
        StorageError::InvalidRange { .. } => AgentFileError::PartMisaligned,
        error => error.into(),
    })?;
    if part.offset + sealed.plain_len < declared_size && sealed.plain_len < PART_MIN_SIZE {
        return Err(AgentFileError::PartMisaligned);
    }
    send_part(state, streams, caller, &part, sealed).await
}

/// Finishes exactly the declared bytes and publishes the version in one write.
pub async fn report_agent_file(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    report: StoreReport<'_>,
) -> Result<AgentFileCompleted, AgentFileError> {
    let prepared = prepare_agent_file_report(state, streams, caller, report).await?;
    state
        .run_retrying_write(async |write| complete_agent_file(write, caller, prepared).await)
        .await
}

/// Checks a report and finishes its object, so no write waits on the blob store.
pub async fn prepare_agent_file_report<'a>(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    report: StoreReport<'a>,
) -> Result<PreparedReport<'a>, AgentFileError> {
    let reported_at = now_millis()?;
    let (parent, row) = read_report_store(state, caller, &report).await?;
    report_ready(&row, caller, &state.settings().catalogs, report.sent)?;
    if row.completed_at.is_some() {
        return Ok(PreparedReport {
            report,
            reported_at,
            content: None,
            attempt_id: None,
        });
    }
    finish_object(streams, &row).await?;
    let name = stored_name(&parent)?;
    if is_office_extract_upload(state, name) {
        prepare_office_extract_report(state, caller, report, reported_at).await
    } else {
        let bytes = version_bytes(streams, &row).await?;
        let content = Some(
            scan_and_prepare_text(
                state,
                streams,
                caller,
                &report,
                ScanInput {
                    name,
                    row: &row,
                    bytes,
                },
            )
            .await?,
        );
        Ok(PreparedReport {
            report,
            reported_at,
            content,
            attempt_id: None,
        })
    }
}

/// Publishes a prepared report's version; a completed store answers the same file and writes nothing.
pub async fn complete_agent_file(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: PreparedReport<'_>,
) -> Result<AgentFileCompleted, AgentFileError> {
    let attempt_id = prepared.attempt_id;
    write
        .begin_operation(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(prepared.report.at.as_ref(), prepared.report.store),
        )
        .await??;
    complete_agent_file_body(
        write,
        caller,
        prepared,
        attempt_id.map(ExtractFence::Attempt),
    )
    .await
}

pub(super) async fn complete_office_extract(
    state: &LibraryState,
    caller: &Caller,
    prepared: PreparedReport<'_>,
) -> Result<AgentFileCompleted, AgentFileError> {
    if caller.is_agent() {
        return state
            .run_retrying_write(async |write| {
                complete_agent_file(write, caller, prepared.clone()).await
            })
            .await;
    }
    let fence = prepared.attempt_id.map(ExtractFence::Attempt);
    let target_store = prepared.report.store.to_owned();
    complete_fenced_person_extract(state, caller, prepared, (&target_store, fence)).await
}

async fn complete_fenced_person_extract(
    state: &LibraryState,
    caller: &Caller,
    prepared: PreparedReport<'_>,
    (target_store, fence): (&str, Option<ExtractFence>),
) -> Result<AgentFileCompleted, AgentFileError> {
    crate::retry_stale_plan(
        || async {
            let mut current = caller.clone();
            for attempt in 0..=STALE_PLAN_RERUNS {
                let prepared = prepared.clone();
                let outcome = state
                    .run_write(async |write| {
                        let live = match begin_fenced_person_settlement(
                            write,
                            &current,
                            WriteOperation::CompleteAgentFile,
                            store_target(None, target_store),
                        )
                        .await?
                        {
                            Ok(live) => live,
                            Err(refreshed) => return Err(FencedStep::RefreshCaller(refreshed)),
                        };
                        complete_agent_file_body(write, &live, prepared, fence)
                            .await
                            .map_err(FencedStep::Failed)
                    })
                    .await;
                match outcome {
                    Ok(completed) => return Ok(completed),
                    Err(FencedStep::RefreshCaller(refreshed)) if attempt < STALE_PLAN_RERUNS => {
                        current = refreshed;
                    }
                    Err(FencedStep::RefreshCaller(_)) => {
                        return Err(AgentFileError::Access(SpaceAccessError::StalePlan.into()));
                    }
                    Err(FencedStep::Failed(error)) => return Err(error),
                }
            }
            Err(AgentFileError::Access(SpaceAccessError::StalePlan.into()))
        },
        is_stale_plan,
    )
    .await
}

async fn complete_agent_file_body(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: PreparedReport<'_>,
    fence: Option<ExtractFence>,
) -> Result<AgentFileCompleted, AgentFileError> {
    let PreparedReport {
        report,
        reported_at,
        content,
        ..
    } = prepared;
    let (task, parent, row) = checked_store(
        write.access(),
        caller,
        report.at.as_ref(),
        report.store,
        StoreCheck::Complete,
    )
    .await?;
    report_ready(
        &row,
        caller,
        &write.state().settings().catalogs,
        report.sent,
    )?;
    if row.completed_at.is_some() {
        write.finish_without_record();
        return replayed(
            write.transaction(),
            write.state().settings(),
            caller,
            (parent, &row),
            (encode_task_id(task.random_id), task.title),
        )
        .await;
    }
    check_file_report((write.state(), write.handle()), &task, caller).await?;
    check_report_name(&parent, &row)?;
    publish_prepared_file(
        write,
        caller,
        (task, parent, row),
        (reported_at, fence),
        content,
    )
    .await
}

fn check_report_name(parent: &file::Model, row: &version::Model) -> Result<(), AgentFileError> {
    if row.agent_id.is_none() && parent.latest_version.is_some() {
        return Err(AgentFileError::StoreNameTaken);
    }
    Ok(())
}

const OFFICE_REPORT_POLL: Duration = Duration::from_millis(500);

enum FencedStep {
    Failed(AgentFileError),
    RefreshCaller(Caller),
}

impl From<AgentFileError> for FencedStep {
    fn from(error: AgentFileError) -> Self {
        Self::Failed(error)
    }
}

impl From<anyhow::Error> for FencedStep {
    fn from(error: anyhow::Error) -> Self {
        Self::Failed(error.into())
    }
}

enum OfficePoll {
    Committed,
    JobMissing,
    Pending,
}

struct ExtractCallerColumns {
    agent_sign_in_id: Option<Uuid>,
    person_sign_in_id: Option<Uuid>,
    agent_session_key: Option<String>,
    channel: Option<&'static str>,
}

fn is_stale_plan(error: &AgentFileError) -> bool {
    matches!(
        error,
        AgentFileError::Access(TaskAccessError::Space(SpaceAccessError::StalePlan))
    )
}

fn is_office_extract_upload(state: &LibraryState, name: &str) -> bool {
    state.settings().preview_kinds.contains(&PreviewKind::Office)
        && matches!(
            file_scan::classify_file_kind(name),
            "document" | "slides" | "spreadsheet"
        )
}

async fn prepare_office_extract_report<'a>(
    state: &LibraryState,
    caller: &Caller,
    report: StoreReport<'a>,
    reported_at: i64,
) -> Result<PreparedReport<'a>, AgentFileError> {
    if insert_extract_job(state, caller, &report).await? {
        wait_for_office_extract(state, caller, &report).await?;
    }
    Ok(PreparedReport {
        report,
        reported_at,
        content: None,
        attempt_id: None,
    })
}

async fn insert_extract_job(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
) -> Result<bool, AgentFileError> {
    let caller_columns = extract_caller_columns(caller)?;
    state
        .run_retrying_write(async |write| {
            write
                .begin_operation(
                    caller,
                    WriteOperation::CompleteAgentFile,
                    store_target(report.at.as_ref(), report.store),
                )
                .await??;
            let (task, parent, row) = checked_store(
                write.access(),
                caller,
                report.at.as_ref(),
                report.store,
                StoreCheck::Complete,
            )
            .await?;
            report_ready(
                &row,
                caller,
                &write.state().settings().catalogs,
                report.sent,
            )?;
            if row.completed_at.is_some() {
                write.finish_without_record();
                return Ok::<_, AgentFileError>(false);
            }
            check_file_report((write.state(), write.handle()), &task, caller).await?;
            check_report_name(&parent, &row)?;
            let kind = file_scan::classify_file_kind(stored_name(&parent)?);
            let now = database_now(write.transaction()).await?;
            let mut job = pending_job(&row, now, (kind, rendition_name(RenditionKind::Extract)));
            job.size = Set(i64::try_from(received(&row)?).map_err(|_| StorageError::Corrupt)?);
            job.agent_sign_in_id = Set(caller_columns.agent_sign_in_id);
            job.person_sign_in_id = Set(caller_columns.person_sign_in_id);
            job.agent_session_key = Set(caller_columns.agent_session_key.clone());
            job.channel = Set(caller_columns.channel.map(str::to_owned));
            RenderJobRepository::builder()
                .connection(write.transaction())
                .build()
                .insert_pending(vec![job])
                .await?;
            write.finish_without_record();
            Ok(true)
        })
        .await
}

fn extract_caller_columns(caller: &Caller) -> Result<ExtractCallerColumns, AgentFileError> {
    if caller.is_agent() {
        let sign_in = caller
            .agent_sign_in_id
            .as_deref()
            .and_then(stored_id)
            .ok_or(CallerError::InvalidSession)?;
        let channel = match caller.channel {
            Some(ActorChannel::WebApi) => Some("web_api"),
            Some(ActorChannel::Mcp) => Some("mcp"),
            None => None,
            Some(ActorChannel::Web | ActorChannel::Cli) => {
                return Err(CallerError::InvalidSession.into());
            }
        };
        return Ok(ExtractCallerColumns {
            agent_sign_in_id: Some(sign_in),
            person_sign_in_id: None,
            agent_session_key: caller.agent_session_key.clone(),
            channel,
        });
    }
    let sign_in = person_store_sign_in(caller)?;
    let channel = match caller.channel {
        Some(ActorChannel::Web) => Some("web"),
        Some(ActorChannel::Cli) => Some("cli"),
        None => None,
        Some(ActorChannel::WebApi | ActorChannel::Mcp) => {
            return Err(CallerError::InvalidSession.into());
        }
    };
    Ok(ExtractCallerColumns {
        agent_sign_in_id: None,
        person_sign_in_id: Some(sign_in),
        agent_session_key: None,
        channel,
    })
}

async fn wait_for_office_extract(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
) -> Result<(), AgentFileError> {
    let deadline = Instant::now() + state.settings().core.report_wait;
    loop {
        match poll_office_extract_once(state, caller, report).await? {
            OfficePoll::Committed => return Ok(()),
            OfficePoll::JobMissing => return Err(AgentFileError::StoreEnded),
            OfficePoll::Pending => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(AgentFileError::InProgress);
                }
                sleep(OFFICE_REPORT_POLL.min(remaining)).await;
            }
        }
    }
}

async fn poll_office_extract_once(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
) -> Result<OfficePoll, AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(report.at.as_ref(), report.store),
            async |handle| {
                if !caller.is_agent() {
                    let lookup = person_sign_in_lookup(caller)?;
                    state
                        .signed_in_person(handle.transaction(), lookup)
                        .await?
                        .ok_or(CallerError::SessionEnded)?;
                }
                let (task, parent, row) = checked_store(
                    OperationAccess::Read(handle),
                    caller,
                    report.at.as_ref(),
                    report.store,
                    StoreCheck::Report,
                )
                .await?;
                report_ready(&row, caller, &state.settings().catalogs, report.sent)?;
                if row.completed_at.is_some() {
                    return Ok::<_, AgentFileError>(OfficePoll::Committed);
                }
                check_file_report((state, handle), &task, caller).await?;
                check_report_name(&parent, &row)?;
                let has_job = RenderJobRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .for_version(row.id)
                    .await?
                    .into_iter()
                    .any(|job| job.rendition_kind == rendition_name(RenditionKind::Extract));
                Ok(if has_job {
                    OfficePoll::Pending
                } else {
                    OfficePoll::JobMissing
                })
            },
        )
        .await
}

fn person_sign_in_lookup(caller: &Caller) -> Result<PersonSignInLookup, AgentFileError> {
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let person = require_stored_id(&caller.person_id)?;
    let sign_in = person_store_sign_in(caller)?;
    Ok(PersonSignInLookup::builder()
        .tenant_id(tenant_id)
        .sign_in(sign_in)
        .person(person)
        .channel(caller.channel)
        .build())
}

async fn begin_fenced_person_settlement(
    write: &mut Write<'_>,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
) -> Result<Result<Caller, Caller>, AgentFileError> {
    let planned_space_id = write
        .begin_operation_deferring_allowance(caller, operation, target)
        .await??;
    let lookup = person_sign_in_lookup(caller)?;
    let mut fresh = write
        .state()
        .lock_person_authority(write.transaction(), lookup)
        .await?
        .ok_or(CallerError::SessionEnded)?;
    if !same_authority(&fresh, caller) {
        fresh.sign_in_device = caller.sign_in_device.clone();
        return Ok(Err(fresh));
    }
    write
        .allow_write(&fresh, operation, planned_space_id.as_deref(), None)
        .await??;
    let account_id = require_stored_id(
        fresh
            .account_id
            .as_deref()
            .ok_or(CallerError::SessionEnded)?,
    )?;
    let device = write
        .state()
        .lock_person_sign_in(write.transaction(), account_id, lookup)
        .await?
        .ok_or(CallerError::SessionEnded)?;
    fresh.sign_in_device = device;
    write.act_as(&fresh);
    Ok(Ok(fresh))
}

fn same_authority(left: &Caller, right: &Caller) -> bool {
    left.org_role == right.org_role
        && left.account_id == right.account_id
        && left.tenant_id == right.tenant_id
        && left.tenant_kind == right.tenant_kind
        && left.person_id == right.person_id
        && left.person_sign_in_id == right.person_sign_in_id
        && left.channel == right.channel
}

async fn check_extract_fence(
    tx: &DatabaseTransaction,
    version_id: Uuid,
    fence: ExtractFence,
) -> Result<bool, AgentFileError> {
    let jobs = RenderJobRepository::builder().connection(tx).build();
    let Some(job) = jobs
        .for_version(version_id)
        .await?
        .into_iter()
        .find(|job| job.rendition_kind == rendition_name(RenditionKind::Extract))
    else {
        return Ok(false);
    };
    let Some(locked) = jobs.lock(job.id).await? else {
        return Ok(false);
    };
    let now = database_now(tx).await?.fixed_offset();
    Ok(match fence {
        ExtractFence::Attempt(attempt) => {
            locked.state == "pending" && locked.attempt_id == Some(attempt)
        }
        ExtractFence::Lapsed => {
            locked.state == "pending"
                && locked.attempts >= MAX_JOB_ATTEMPTS
                && locked.claimed_until.is_some_and(|until| until < now)
        }
    })
}

async fn publish_prepared_file(
    write: &mut Write<'_>,
    caller: &Caller,
    (mut task, parent, row): (space_task::Model, file::Model, version::Model),
    (reported_at, fence): (i64, Option<ExtractFence>),
    content: Option<PreparedVersion>,
) -> Result<AgentFileCompleted, AgentFileError> {
    let location = version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    lock_scope_for_publish(write.transaction(), &scope_chain(&row)?).await?;
    if let Some(fence) = fence
        && !check_extract_fence(write.transaction(), row.id, fence).await?
    {
        return Err(AgentFileError::StoreEnded);
    }
    if !take_bytes(write.transaction(), &location).await? {
        return Err(AgentFileError::StoreEnded);
    }
    let (time, state) = if caller.is_agent() {
        super::task_leases::renew(write, caller, &mut task).await?;
        (
            reported_at.max(wire_time(task.last_activity_at)),
            FileVersionState::Draft,
        )
    } else if task.state == "done" {
        (reported_at, FileVersionState::Final)
    } else {
        (reported_at, FileVersionState::Draft)
    };
    let id = row.id;
    let size = received(&row)?;
    let content = content.ok_or(StorageError::Corrupt)?;
    let (parent, row) =
        persist_completed_file(write.transaction(), parent, row, (time, state), content).await?;
    let task_id = encode_task_id(task.random_id);
    let title = if caller.is_agent() {
        record_file_work(write, task, time).await?
    } else {
        task.title
    };
    finish_completed_file(write, caller, (parent, &row), (id, size), (task_id, title)).await
}

async fn finish_completed_file(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, row): (file::Model, &version::Model),
    (id, size): (Uuid, u64),
    task: (String, String),
) -> Result<AgentFileCompleted, AgentFileError> {
    write
        .settle_store(id, Some(size), StorageOrigin::Inline)
        .await?;
    record_file_uploaded(write, caller, &parent, row.version_number, size);
    completed(
        write.transaction(),
        write.state().settings(),
        caller,
        (parent, row),
        task,
    )
    .await
}

fn record_file_uploaded(
    write: &mut Write<'_>,
    caller: &Caller,
    parent: &file::Model,
    number: Option<i64>,
    size: u64,
) {
    let mut refs = agent_file_refs(parent);
    refs.version = number;
    write.record_metadata(
        WriteOperation::CompleteAgentFile,
        &caller.tenant_id,
        vec![refs],
        BTreeMap::from([
            ("version".into(), json!(number)),
            ("size".into(), json!(size)),
        ]),
    );
}

async fn persist_completed_file(
    transaction: &DatabaseTransaction,
    parent: file::Model,
    row: version::Model,
    (time, state): (i64, FileVersionState),
    content: PreparedVersion,
) -> Result<(file::Model, version::Model), AgentFileError> {
    let number = next_file_version(&parent)?;
    let size = received(&row)? as i64;
    let mut row = row.into_active_model();
    if let Some(extracted) = content.extracted {
        if !take_bytes(transaction, &extracted.location).await? {
            return Err(AgentFileError::StoreEnded);
        }
        row.text_storage_key = Set(Some(extracted.location.as_str().to_owned()));
        row.text_size = Set(Some(extracted.plain_size as i64));
        row.hidden_runs = Set(Some(extracted.hidden_runs as i64));
        row.text_lines = Set(extracted
            .lines
            .map(i64::try_from)
            .transpose()
            .map_err(|_| StorageError::Corrupt)?);
    }
    row.version_number = Set(Some(number));
    row.state = Set(Some(state.as_str().to_owned()));
    row.size = Set(Some(size));
    row.content_hash = Set(Some(content.hash));
    row.scanned = Set(Some(content.scanned));
    row.completed_at = Set(Some(stored_time(time)?));
    row.multipart = Set(None);
    let versions = AgentFileVersionRepository::builder()
        .connection(transaction)
        .build();
    if let Some(previous) = parent.latest_version {
        versions.supersede_latest(parent.id, previous).await?;
    }
    let row = versions.update(row).await?;
    RenderJobRepository::builder()
        .connection(transaction)
        .build()
        .delete_extract_for_version(row.id)
        .await?;
    let mut parent = parent.into_active_model();
    parent.latest_version = Set(row.version_number);
    parent.agent_id = Set(row.agent_id);
    parent.role = Set(row.role.clone());
    parent.summary = Set(row.summary.clone());
    parent.completed_at = Set(row.completed_at);
    let parent = AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .update(parent)
        .await?;
    Ok((parent, row))
}

fn next_file_version(parent: &file::Model) -> Result<i64, AgentFileError> {
    parent
        .latest_version
        .unwrap_or_default()
        .checked_add(1)
        .ok_or_else(|| anyhow::anyhow!("File version number exhausted").into())
}

/// Checks the caller and covering tombstones on every whole or range read.
pub async fn read_agent_file_content(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    read: FileContentRead<'_>,
) -> Result<AgentFileContent, AgentFileError> {
    let (parent, row) = state
        .run_read(
            caller,
            "get_file_url",
            CallTarget::Space(read.space),
            async |handle| {
                checked_content(
                    handle,
                    caller,
                    FileAt {
                        space: read.space,
                        file: read.key,
                    },
                    read.version,
                )
                .await
            },
        )
        .await?;
    let file_name = stored_name(&parent)?.to_owned();
    let location = version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    let key = streams.keys.for_read(&scope_chain(&row)?).await?;
    let size = row.size.ok_or(AgentFileError::NotUploaded)? as u64;
    let range = read.range.and_then(|range| range.resolve(size));
    let sealed_size = sealed_len(size);
    let bytes = content_bytes(streams, &key, &location, sealed_size, range.clone()).await?;
    Ok(AgentFileContent {
        file_name,
        size,
        range,
        bytes,
    })
}

pub fn file_location_owners() -> Vec<Arc<dyn LocationOwner>> {
    vec![Arc::new(FileLocations)]
}
/// Registers file purge jobs with the same event log used by ordinary writes.
/// Settlement, event consumers and purge progress share the supplied job transaction.
pub fn file_purge_functions(
    entitlements: Arc<dyn Entitlements>,
    events: EventLog,
    settings: &Settings,
) -> Vec<Arc<dyn PurgeFunction>> {
    let step_rows = u64::from(settings.file_purge_step_rows.get());
    let deliverable_step_rows = u64::from(settings.purge_batch_rows.get())
        .saturating_sub(step_rows)
        .max(1);
    [
        ScopeKind::Tenant,
        ScopeKind::Space,
        ScopeKind::Record,
        ScopeKind::File,
        ScopeKind::Version,
    ]
    .into_iter()
    .flat_map(|kind| {
        let entitlements = &entitlements;
        let events = &events;
        [
            ErasureCause::Deletion,
            ErasureCause::Erasure,
            ErasureCause::Removal,
        ]
        .into_iter()
        .map(move |cause| {
            Arc::new(FilePurge {
                kind,
                cause,
                step_rows,
                deliverable_step_rows,
                entitlements: entitlements.clone(),
                events: events.clone(),
            }) as Arc<dyn PurgeFunction>
        })
    })
    .collect()
}

/// Returns a file's authenticated content address by its ID alone, without opening the key or blob; one in no space the caller can read is `NotFound`.
pub async fn get_agent_file_download(
    state: &LibraryState,
    caller: &Caller,
    file_id: &str,
    version: Option<i64>,
) -> Result<AgentFileDownload, AgentFileError> {
    state
        .run_read(
            caller,
            "get_file_url",
            CallTarget::Object(TargetKind::File, file_id),
            async |handle| {
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let space = file_space(handle, caller, file_id).await?.to_string();
                let (parent, row) = checked_content(
                    handle,
                    caller,
                    FileAt {
                        space: &space,
                        file: file_id,
                    },
                    version,
                )
                .await
                .map_err(unknown_file)?;
                let download = content_address(
                    handle,
                    caller,
                    &parent,
                    &state.settings().authorization_server,
                    "content",
                )
                .await?;
                let number = row.version_number.ok_or(StorageError::Corrupt)?;
                let download = format!("{download}?v={number}");
                let stored = row.state.as_deref().map(FileVersionState::from_db);
                let state = if row.agent_id.is_some() {
                    TurnedDown::load(handle.transaction(), from_ref(&parent))
                        .await?
                        .state(parent.id, Some(number as u64), stored.transpose()?)
                        .filter(|state| {
                            matches!(
                                state,
                                FileVersionState::Canceled | FileVersionState::Declined
                            )
                        })
                } else {
                    None
                };
                Ok(AgentFileDownload { download, state })
            },
        )
        .await
}

/// Reads a completed file version with extracted text and hidden-run count for scanned kinds, or metadata and download address otherwise.
pub async fn read_agent_file(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    file_id: &str,
    version: Option<i64>,
) -> Result<AgentFileRead, AgentFileError> {
    let (detail, download, text_ref) = state
        .run_read(
            caller,
            "get_file",
            CallTarget::Object(TargetKind::File, file_id),
            async |handle| read_agent_file_record(state, handle, caller, file_id, version).await,
        )
        .await?;
    let limit = state.settings().core.files.scanned_text;
    read_file_text(streams, detail, download, text_ref, limit).await
}

pub(super) type FileTextRef = (Location, u64, ScopeChain);

pub(super) async fn read_file_text(
    streams: &FileStreams,
    mut detail: FileDetailBody,
    download: Option<String>,
    text_ref: Option<FileTextRef>,
    text_limit: usize,
) -> Result<AgentFileRead, AgentFileError> {
    if let Some((location, plain_size, chain)) = text_ref {
        let key = streams.keys.for_read(&chain).await?;
        let rendered = read_texts_object(streams, &key, &location, plain_size, text_limit).await?;
        if let FileDetailBody::Live(detail) = &mut detail {
            detail.file.file.text = Some(rendered.text);
        }
        return Ok(AgentFileRead {
            detail,
            hidden_runs: Some(rendered.hidden_runs),
            text_cut: rendered.text_cut,
            download,
        });
    }
    Ok(AgentFileRead {
        detail,
        hidden_runs: None,
        text_cut: None,
        download,
    })
}

async fn read_agent_file_record(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    file_id: &str,
    version: Option<i64>,
) -> Result<(FileDetailBody, Option<String>, Option<FileTextRef>), AgentFileError> {
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let space = file_space(handle, caller, file_id).await?.to_string();
    let parent = path_file(
        handle,
        caller,
        &space,
        ItemRef::parse(KeyKind::File, file_id),
    )
    .await
    .map_err(unknown_file)?;
    let (detail, text_ref) =
        read_file_detail(state, handle.transaction(), caller, &parent, version).await?;
    let download = if let FileDetailBody::Live(detail) = &detail
        && let Some(number) = detail.file.file.version
    {
        let address = content_address(
            handle,
            caller,
            &parent,
            &state.settings().authorization_server,
            "content",
        )
        .await?;
        Some(format!("{address}?v={number}"))
    } else {
        None
    };
    Ok((detail, download, text_ref))
}

pub(super) async fn read_file_detail(
    state: &LibraryState,
    tx: &DatabaseTransaction,
    caller: &Caller,
    parent: &file::Model,
    version: Option<i64>,
) -> Result<(FileDetailBody, Option<FileTextRef>), AgentFileError> {
    let row = resolve_file_version(tx, parent, version).await?;
    if let Some(erased) = erased_version(tx, row.as_ref()).await? {
        return Ok((FileDetailBody::Erased(erased), None));
    }
    let text_ref = row.as_ref().map(scanned_text_ref).transpose()?.flatten();
    let detail = file_detail(state, tx, caller, parent.clone(), row.as_ref()).await?;
    Ok((FileDetailBody::Live(Box::new(detail)), text_ref))
}

async fn file_space(
    handle: OperationHandle<'_>,
    caller: &Caller,
    file: &str,
) -> Result<Uuid, AgentFileError> {
    AgentFileRepository::builder()
        .connection(handle.transaction())
        .build()
        .space_of(&caller.tenant_id, file)
        .await?
        .ok_or(AgentFileError::NotFound)
}

pub(super) async fn resolve_file_version(
    tx: &DatabaseTransaction,
    parent: &file::Model,
    selected: Option<i64>,
) -> Result<Option<version::Model>, AgentFileError> {
    if selected.is_some_and(|number| number <= 0 || Some(number) > parent.latest_version) {
        return Err(AgentFileError::NotFound);
    }
    let scopes = file_scopes(parent.tenant_id, parent);
    let tombstones = covering_tombstones(tx, &scopes).await?;
    if let Some(tombstone) = pick_tombstone(&scopes, &tombstones) {
        let version = if parent.link_address.is_some() {
            None
        } else {
            selected
                .or(parent.latest_version)
                .and_then(|n| u64::try_from(n).ok())
                .filter(|n| *n > 0)
        };
        let tombstone_code = gone_code(tombstone.cause).to_owned();
        let tombstone_values = erased_values(version, Some(tombstone.created_at));
        let tombstone = gone_line(&tombstone_code, &tombstone_values);
        return Err(AgentFileError::VersionDeleted {
            tombstone,
            tombstone_code: Some(tombstone_code),
            tombstone_values: Some(tombstone_values),
        });
    }
    if parent.link_address.is_some() && selected.is_none() {
        return Ok(None);
    }
    let number = selected
        .or(parent.latest_version)
        .filter(|number| *number > 0)
        .ok_or(AgentFileError::NotFound)?;
    Ok(Some(
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .by_file_and_number(parent.id, number)
            .await?
            .ok_or(AgentFileError::NotFound)?,
    ))
}

pub(super) async fn erased_version(
    tx: &DatabaseTransaction,
    row: Option<&version::Model>,
) -> Result<Option<ErasedFileVersion>, AgentFileError> {
    let Some(row) = row else {
        return Ok(None);
    };
    let number = row.version_number.ok_or(StorageError::Corrupt)? as u64;
    Ok(version_erasure(tx, row)
        .await?
        .map(|(tombstone_code, erased_at)| {
            let tombstone_values = erased_values(Some(number), erased_at);
            ErasedFileVersion {
                number,
                tombstone: gone_line(&tombstone_code, &tombstone_values).english(),
                tombstone_code,
                tombstone_values,
            }
        }))
}

async fn version_erasure(
    db: &impl ConnectionTrait,
    row: &version::Model,
) -> Result<Option<(String, Option<DateTime<FixedOffset>>)>, StorageError> {
    Ok(match &row.tombstone_code {
        Some(code) => Some((code.clone(), row.erased_at)),
        None => {
            let scopes = version_scopes(row);
            let tombstones = covering_tombstones(db, &scopes).await?;
            pick_tombstone(&scopes, &tombstones).map(|tombstone| {
                (
                    gone_code(tombstone.cause).to_owned(),
                    Some(tombstone.created_at),
                )
            })
        }
    })
}

/// Resolves an authorized upload path without looking at the store or hydrating a version.
pub async fn resolve_path_target(
    state: &LibraryState,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<(String, String), AgentFileError> {
    state
        .run_read(
            caller,
            "get_file",
            CallTarget::Space(at.space),
            async |handle| {
                let file = path_file(
                    handle,
                    caller,
                    at.space,
                    ItemRef::parse(KeyKind::File, at.file),
                )
                .await?;
                Ok((file.space_id.to_string(), file.id.to_string()))
            },
        )
        .await
}

async fn store_answer(
    handle: OperationHandle<'_>,
    caller: &Caller,
    (parent, row): (&file::Model, &version::Model),
    state: &LibraryState,
    (task_id, task_title): (String, String),
) -> Result<AgentFileStore, AgentFileError> {
    let id = row.id;
    let base = &state.settings().authorization_server;
    let address = if caller.is_agent() {
        content_address(handle, caller, parent, base, "upload").await?
    } else {
        format!(
            "{}/v1/namespaces/{}/spaces/{}/files/{}/upload",
            base.trim_end_matches('/'),
            row.tenant_id,
            row.space_id,
            parent.id
        )
    };
    // An agent's tool keeps its token from it, so the address itself lets the bytes be sent.
    let key = caller
        .agent_sign_in_id
        .as_deref()
        .and_then(stored_id)
        .map(|sign_in| format!("&key={}", upload_key(state, id, sign_in)))
        .unwrap_or_default();
    let scanning = RenderJobRepository::builder()
        .connection(handle.transaction())
        .build()
        .for_version(id)
        .await?
        .into_iter()
        .any(|job| job.rendition_kind == rendition_name(RenditionKind::Extract));
    let store_state = if scanning { "scanning" } else { "open" };
    Ok(AgentFileStore {
        removed: Vec::new(),
        id: id.to_string(),
        file_id: parent.id.to_string(),
        version: None,
        key: format_key(KeyKind::File, parent.number),
        short_link: super::short_links::short_link(
            state.settings(),
            super::short_links::LinkKind::File,
            &parent.link_token,
        ),
        space_id: row.space_id.to_string(),
        namespace_id: row.tenant_id.to_string(),
        task_id: task_id.into(),
        upload: format!("{address}?store={id}{key}"),
        state: store_state,
        declared_size: stored_declared_size(row)?,
        received: received(row)?,
        expires_at: stored_expires_at(row)?,
        task_title,
    })
}

pub(super) fn unknown_file(error: AgentFileError) -> AgentFileError {
    match error {
        AgentFileError::Access(
            TaskAccessError::NotFound | TaskAccessError::Space(SpaceAccessError::NotFound),
        ) => AgentFileError::NotFound,
        error => error,
    }
}

// A `texts` object this small is read whole; a larger one only in the ranges an agent is shown.
const TEXTS_READ_WHOLE: u64 = 1 << 20;

#[derive(Clone, Debug, Serialize, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Multipart {
    header: Vec<u8>,
    upload_id: Option<String>,
    parts: Vec<Receipt>,
    pending: Option<Pending>,
}

impl Multipart {
    fn new() -> Result<Self, AgentFileError> {
        Ok(Self {
            header: ObjectHeader::new()?.as_bytes().to_vec(),
            upload_id: None,
            parts: Vec::new(),
            pending: None,
        })
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Receipt {
    number: u32,
    tag: String,
    size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Pending {
    offset: u64,
    number: u32,
    size: u64,
    fingerprint: [u8; 32],
}

enum Overrun {
    Declared,
    Part,
}
enum Claim {
    Changed(u64),
    Progress(u64),
    Upload(Upload, u32),
}
struct FileLocations;
struct FilePurge {
    kind: ScopeKind,
    cause: ErasureCause,
    step_rows: u64,
    deliverable_step_rows: u64,
    entitlements: Arc<dyn Entitlements>,
    events: EventLog,
}

#[derive(Clone, Copy)]
struct FilePurgeRule {
    cause: ErasureCause,
    deliverable_step_rows: u64,
}

struct PurgeKey {
    cursor: FileCursor,
    file: Uuid,
    owner: (Uuid, Uuid),
}

#[derive(Clone, Copy)]
enum FileCursor {
    File(Uuid),
    Version(Uuid),
}

impl FileCursor {
    fn parse(value: &str) -> Result<Self, StorageError> {
        let (prefix, id) = value.rsplit_once(':').ok_or(StorageError::Corrupt)?;
        let id = Uuid::parse_str(id).map_err(|_| StorageError::Corrupt)?;
        match prefix {
            "0:version" => Ok(Self::Version(id)),
            "1:file" => Ok(Self::File(id)),
            _ => Err(StorageError::Corrupt),
        }
    }

    fn encode(self) -> String {
        match self {
            Self::Version(id) => format!("0:version:{id}"),
            Self::File(id) => format!("1:file:{id}"),
        }
    }
}

impl LocationOwner for FileLocations {
    fn names<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>> {
        async move {
            Ok(AgentFileVersionRepository::builder()
                .connection(tx)
                .build()
                .referenced_locations(locations.to_vec())
                .await
                .map_err(|error| StorageError::Other(error.into()))?
                .into_iter()
                .collect())
        }
        .boxed()
    }
}

impl PurgeFunction for FilePurge {
    fn name(&self) -> &'static str {
        "core.files"
    }

    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }

    fn cause(&self) -> ErasureCause {
        self.cause
    }

    fn split<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        scope: &'a Scope,
        after: Option<&'a str>,
        limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async move {
            let keys = ranged_file_keys(tx, scope, after, None, limit + 1).await?;
            if keys.is_empty() || (after.is_none() && keys.len() as u64 <= limit) {
                return Ok(Vec::new());
            }
            Ok(vec![KeyRange {
                from: after.map(str::to_owned),
                to: (keys.len() as u64 > limit).then(|| keys[limit as usize - 1].cursor.encode()),
            }])
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async { Ok(()) }.boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            let mut keys = ranged_file_keys(
                tx,
                request.scope,
                request.from,
                request.to,
                self.step_rows + 1,
            )
            .await?;
            let more = keys.len() as u64 > self.step_rows;
            keys.truncate(self.step_rows as usize);
            let rule = FilePurgeRule {
                cause: self.cause,
                deliverable_step_rows: self.deliverable_step_rows,
            };
            let origins = purge_origins(tx, request.scope, self.cause, &keys).await?;
            let versions = keys
                .iter()
                .take_while(|key| matches!(key.cursor, FileCursor::Version(_)))
                .count();
            if versions > 0
                && request.scope.kind == ScopeKind::Version
                && self.cause != ErasureCause::Removal
                && !purge_file_version_pins(tx, request.scope.id).await?
            {
                return Ok(PurgeStep {
                    done: false,
                    last_key: None,
                });
            }
            // Never take a second set of parent locks after claiming version rows.
            let processed = if versions > 0 {
                purge_versions(
                    tx,
                    request,
                    &keys[..versions],
                    rule,
                    &StorageSettlement {
                        entitlements: self.entitlements.as_ref(),
                        job: Some(PurgeEvents {
                            log: &self.events,
                            origins: &origins,
                        }),
                    },
                )
                .await?
            } else {
                purge_file_parents(tx, request.scope, &keys, rule).await?
            };
            Ok(PurgeStep {
                done: !more && processed == keys.len(),
                last_key: keys[..processed].last().map(|key| key.cursor.encode()),
            })
        }
        .boxed()
    }
}

async fn ranged_file_keys(
    tx: &DatabaseTransaction,
    scope: &Scope,
    from: Option<&str>,
    to: Option<&str>,
    limit: u64,
) -> Result<Vec<PurgeKey>, StorageError> {
    let from = from.map(FileCursor::parse).transpose()?;
    let to = to.map(FileCursor::parse).transpose()?;
    let mut keys = Vec::new();
    if !matches!(from, Some(FileCursor::File(_))) {
        let from = from.and_then(|key| match key {
            FileCursor::Version(id) => Some(id),
            _ => None,
        });
        let to = to.and_then(|key| match key {
            FileCursor::Version(id) => Some(id),
            _ => None,
        });
        keys.extend(
            AgentFileVersionRepository::builder()
                .connection(tx)
                .build()
                .ranged_versions(scope, from, to, limit)
                .await
                .map_err(storage_db)?
                .into_iter()
                .map(|(id, file, tenant, space)| PurgeKey {
                    cursor: FileCursor::Version(id),
                    file,
                    owner: (tenant, space),
                }),
        );
    }
    if scope.kind != ScopeKind::Version
        && !matches!(to, Some(FileCursor::Version(_)))
        && (keys.len() as u64) < limit
    {
        let from = from.and_then(|key| match key {
            FileCursor::File(id) => Some(id),
            _ => None,
        });
        let to = to.and_then(|key| match key {
            FileCursor::File(id) => Some(id),
            _ => None,
        });
        keys.extend(
            AgentFileRepository::builder()
                .connection(tx)
                .build()
                .ranged_files(scope, from, to, limit - keys.len() as u64)
                .await
                .map_err(storage_db)?
                .into_iter()
                .map(|(id, tenant, space)| PurgeKey {
                    cursor: FileCursor::File(id),
                    file: id,
                    owner: (tenant, space),
                }),
        );
    }
    Ok(keys)
}

async fn purge_origins(
    tx: &DatabaseTransaction,
    scope: &Scope,
    cause: ErasureCause,
    keys: &[PurgeKey],
) -> Result<BTreeMap<(Uuid, Uuid), StorageOrigin>, StorageError> {
    let owners: BTreeSet<_> = keys.iter().map(|key| key.owner).collect();
    let tenants: BTreeSet<_> = owners.iter().map(|&(tenant, _)| tenant).collect();
    for &tenant in &tenants {
        lock_live_job_tenant(tx, tenant)
            .await
            .map_err(anyhow::Error::from)?;
    }
    if scope.kind == ScopeKind::Space && cause == ErasureCause::Deletion {
        return Ok(owners
            .into_iter()
            .map(|owner| (owner, StorageOrigin::DeleteSpaceRows))
            .collect());
    }
    let scopes: Vec<_> = tenants
        .into_iter()
        .map(|id| Scope {
            kind: ScopeKind::Tenant,
            id,
        })
        .chain(owners.iter().map(|&(_, id)| Scope {
            kind: ScopeKind::Space,
            id,
        }))
        .collect();
    let tombstones = covering_tombstones(tx, &scopes).await?;
    let deletions: HashSet<_> = tombstones
        .into_iter()
        .filter(|tombstone| tombstone.cause == ErasureCause::Deletion)
        .map(|tombstone| (tombstone.scope.kind.as_str(), tombstone.scope.id))
        .chain((cause == ErasureCause::Deletion).then_some((scope.kind.as_str(), scope.id)))
        .collect();
    Ok(owners
        .into_iter()
        .map(|(tenant, space)| {
            let origin = if deletions.contains(&(ScopeKind::Tenant.as_str(), tenant)) {
                StorageOrigin::DeleteTenantRows
            } else if deletions.contains(&(ScopeKind::Space.as_str(), space)) {
                StorageOrigin::DeleteSpaceRows
            } else {
                StorageOrigin::DeletePurgeScopes
            };
            ((tenant, space), origin)
        })
        .collect())
}

async fn purge_versions(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
    keys: &[PurgeKey],
    rule: FilePurgeRule,
    settlement: &StorageSettlement<'_>,
) -> Result<usize, StorageError> {
    let ids = keys
        .iter()
        .filter_map(|key| match key.cursor {
            FileCursor::Version(id) => Some(id),
            FileCursor::File(_) => None,
        })
        .collect();
    let parent_ids: BTreeSet<_> = keys.iter().map(|key| key.file).collect();
    let files = AgentFileRepository::builder().connection(tx).build();
    let parents = files
        .lock_by_ids_asc(&parent_ids.into_iter().collect::<Vec<_>>())
        .await
        .map_err(storage_db)?;
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let rows = versions.lock_ids(ids).await.map_err(storage_db)?;
    check_version_owners(keys, &parents, &rows)?;
    let now = purge_time(tx).await?;
    let mut erased_at = now;
    if request.scope.kind == ScopeKind::Version
        && let (Some(row), Some(parent)) = (rows.first(), parents.into_iter().next())
        && row.completed_at.is_some()
        && row.erased_at.is_none()
    {
        let Some(at) =
            prepare_version_scrub(tx, &files, (parent, row), (rule, *request.scope), now).await?
        else {
            return Ok(0);
        };
        erased_at = at;
    }
    cleanup_versions(tx, settlement, &rows, request.class, (now.into(), now))
        .await
        .map_err(|error| StorageError::Other(error.into()))?;
    if request.scope.kind != ScopeKind::Version {
        versions
            .delete_ids(rows.iter().map(|row| row.id).collect())
            .await
            .map_err(storage_db)?;
        return Ok(keys.len());
    }
    finish_version_purge(&versions, rows, erased_at, rule.cause).await?;
    Ok(keys.len())
}

async fn finish_version_purge(
    versions: &AgentFileVersionRepository<'_, DatabaseTransaction>,
    rows: Vec<version::Model>,
    erased_at: DateTime<FixedOffset>,
    cause: ErasureCause,
) -> Result<(), StorageError> {
    let Some(row) = rows
        .into_iter()
        .next()
        .filter(|row| row.erased_at.is_none())
    else {
        return Ok(());
    };
    if row.completed_at.is_none() {
        versions
            .delete_ids(vec![row.id])
            .await
            .map_err(storage_db)?;
    } else {
        versions
            .scrub_erased(row, erased_at, gone_code(cause).to_owned())
            .await
            .map_err(storage_db)?;
    }
    Ok(())
}

async fn matching_tombstone_at(
    tx: &DatabaseTransaction,
    scopes: &[Scope],
    target: Scope,
    cause: ErasureCause,
    fallback: DateTime<FixedOffset>,
) -> Result<DateTime<FixedOffset>, StorageError> {
    Ok(covering_tombstones(tx, scopes)
        .await?
        .into_iter()
        .find(|tombstone| tombstone.scope == target && tombstone.cause == cause)
        .map_or(fallback, |tombstone| tombstone.created_at))
}

fn check_version_owners(
    keys: &[PurgeKey],
    parents: &[file::Model],
    rows: &[version::Model],
) -> Result<(), StorageError> {
    let owners: BTreeMap<_, _> = parents
        .iter()
        .map(|parent| (parent.id, (parent.tenant_id, parent.space_id)))
        .collect();
    let planned: BTreeMap<_, _> = keys
        .iter()
        .filter_map(|key| match key.cursor {
            FileCursor::Version(id) => Some((id, (key.file, key.owner))),
            FileCursor::File(_) => None,
        })
        .collect();
    for row in rows {
        let owner = (row.tenant_id, row.space_id);
        if planned.get(&row.id) != Some(&(row.file_id, owner))
            || owners.get(&row.file_id) != Some(&owner)
        {
            return Err(StorageError::Corrupt);
        }
    }
    Ok(())
}

async fn prepare_version_scrub(
    tx: &DatabaseTransaction,
    files: &AgentFileRepository<'_, DatabaseTransaction>,
    (parent, row): (file::Model, &version::Model),
    (rule, target): (FilePurgeRule, Scope),
    now: DateTime<FixedOffset>,
) -> Result<Option<DateTime<FixedOffset>>, StorageError> {
    let at = matching_tombstone_at(tx, &version_scopes(row), target, rule.cause, now).await?;
    let remaining = purge_deliverable_references(
        tx,
        &[parent.id],
        Some(row.version_number.ok_or(StorageError::Corrupt)?),
        ScopeKind::Version,
        (rule, Some(at)),
    )
    .await?;
    if remaining.is_some() {
        return Ok(None);
    }
    if parent.latest_version == row.version_number {
        let mut active = parent.into_active_model();
        active.agent_id = Set(None);
        active.summary = Set(None);
        active.role = Set(None);
        active.completed_at = Set(None);
        files.update(active).await.map_err(storage_db)?;
    }
    Ok(Some(at))
}

async fn purge_file_parents(
    tx: &DatabaseTransaction,
    scope: &Scope,
    keys: &[PurgeKey],
    rule: FilePurgeRule,
) -> Result<usize, StorageError> {
    if keys.is_empty() {
        return Ok(0);
    }
    let planned: BTreeMap<_, _> = keys.iter().map(|key| (key.file, key.owner)).collect();
    let ids: Vec<_> = keys.iter().map(|key| key.file).collect();
    let files = AgentFileRepository::builder().connection(tx).build();
    for row in files.lock_by_ids_asc(&ids).await.map_err(storage_db)? {
        if planned.get(&row.id) != Some(&(row.tenant_id, row.space_id)) {
            return Err(StorageError::Corrupt);
        }
    }
    let held = AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .has_children_for_files(&ids)
        .await
        .map_err(storage_db)?;
    // Another range may still own a child. Resume before its parent.
    let ready = ids
        .iter()
        .position(|id| held.contains(id))
        .unwrap_or(ids.len());
    let ids = &ids[..ready];
    let at = if scope.kind == ScopeKind::Tenant {
        None
    } else {
        let now = purge_time(tx).await?;
        Some(matching_tombstone_at(tx, from_ref(scope), *scope, rule.cause, now).await?)
    };
    let remaining = purge_deliverable_references(tx, ids, None, scope.kind, (rule, at)).await?;
    let ready = remaining.map_or(ids.len(), |file| ids.partition_point(|id| *id < file));
    files
        .delete_ids(ids[..ready].to_vec())
        .await
        .map_err(storage_db)?;
    Ok(ready)
}

async fn purge_deliverable_references(
    tx: &DatabaseTransaction,
    file_ids: &[Uuid],
    version: Option<i64>,
    kind: ScopeKind,
    (rule, at): (FilePurgeRule, Option<DateTime<FixedOffset>>),
) -> Result<Option<Uuid>, StorageError> {
    let deliverables = TaskResultDeliverableRepository::builder()
        .connection(tx)
        .build();
    let limit = rule.deliverable_step_rows;
    let mut references = deliverables
        .references_to_files(file_ids, version, limit + 1)
        .await
        .map_err(storage_db)?;
    let remaining = references.get(limit as usize).map(|(file, _)| *file);
    references.truncate(limit as usize);
    let ids = references.into_iter().map(|(_, id)| id).collect::<Vec<_>>();
    if kind == ScopeKind::Tenant {
        deliverables.delete_ids(&ids).await.map_err(storage_db)?;
    } else {
        let values = erased_values(None, at);
        let tombstone = DeliverableTombstone {
            code: gone_code(rule.cause),
            values: (!values.is_empty()).then_some(Value::Object(values)),
            deleted_name: None,
        };
        deliverables
            .tombstone_ids(&ids, &tombstone)
            .await
            .map_err(storage_db)?;
    }
    Ok(remaining)
}

fn storage_db(error: DbErr) -> StorageError {
    StorageError::Other(error.into())
}

async fn purge_time(tx: &DatabaseTransaction) -> Result<DateTime<FixedOffset>, StorageError> {
    let query = Query::select()
        .expr_as(Expr::current_timestamp(), Alias::new("now"))
        .to_owned();
    let time: DateTime<Utc> = tx
        .query_one(&query)
        .await
        .map_err(storage_db)?
        .ok_or(StorageError::Corrupt)?
        .try_get("", "now")
        .map_err(storage_db)?;
    Ok(time.fixed_offset())
}

/// Cleans rows claimed under their parent locks in the same write.
pub(super) async fn cleanup_file_versions(
    tx: &DatabaseTransaction,
    entitlements: &dyn Entitlements,
    rows: &[version::Model],
    class: PurgeClass,
    deadline: SystemTime,
) -> Result<(), AgentFileError> {
    if rows.is_empty() {
        return Ok(());
    }
    cleanup_versions(
        tx,
        &StorageSettlement {
            entitlements,
            job: None,
        },
        rows,
        class,
        (deadline, purge_time(tx).await?),
    )
    .await
}

async fn cleanup_versions(
    tx: &DatabaseTransaction,
    settlement: &StorageSettlement<'_>,
    rows: &[version::Model],
    class: PurgeClass,
    (deadline, now): (SystemTime, DateTime<FixedOffset>),
) -> Result<(), AgentFileError> {
    let ids: Vec<_> = rows.iter().map(|row| row.id).collect();
    let jobs = RenderJobRepository::builder().connection(tx).build();
    let renditions = jobs.recorded_locations_for_versions(&ids).await?;
    queue_rendition_bytes(tx, &renditions, class, now).await?;
    jobs.delete_for_versions(&ids).await?;
    if rows.is_empty() {
        return Ok(());
    }
    settlement
        .settle_versions(tx, rows, now.with_timezone(&Utc))
        .await?;
    let mut locations = Vec::new();
    for row in rows.iter().filter(|row| row.erased_at.is_none()) {
        let original = row
            .storage_key
            .as_deref()
            .map(version_location)
            .transpose()?
            .flatten();
        if row.completed_at.is_none()
            && let Some(location) = &original
        {
            take_bytes(tx, location).await?;
        }
        locations.extend(original);
        locations.extend(
            row.text_storage_key
                .as_deref()
                .map(text_location)
                .transpose()?
                .flatten(),
        );
    }
    for chunk in locations.chunks(RESULT_BATCH) {
        record_bytes_many(tx, chunk, class, deadline, now).await?;
    }
    Ok(())
}

pub(super) async fn content_bytes(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    sealed_size: u64,
    range: Option<Range<u64>>,
) -> Result<ByteStream<'static>, AgentFileError> {
    if let Some(range) = range {
        let range = open_range(key, location, sealed_size, range)?;
        let header = read_header(streams, location.as_str(), range.header.end).await?;
        let frames = streams
            .blobs
            .read(
                location.as_str(),
                Some(range.frames.clone()),
                range.frames.end - range.frames.start,
            )
            .await?;
        Ok(range.open(header.into(), frames))
    } else {
        Ok(open(
            key,
            location,
            sealed_size,
            streams
                .blobs
                .read(location.as_str(), None, sealed_size)
                .await?,
        ))
    }
}

async fn read_header(
    streams: &FileStreams,
    location: &str,
    len: u64,
) -> Result<Vec<u8>, StorageError> {
    streams
        .blobs
        .read(location, Some(0..len), len)
        .await?
        .try_fold(Vec::new(), |mut all, chunk| async move {
            all.extend_from_slice(&chunk);
            Ok(all)
        })
        .await
}

fn multipart(row: &version::Model) -> Result<Multipart, AgentFileError> {
    serde_json::from_value(row.multipart.clone().ok_or(StorageError::Corrupt)?)
        .map_err(|error| AgentFileError::Internal(error.into()))
}

pub(super) fn scope_chain(row: &version::Model) -> Result<ScopeChain, AgentFileError> {
    Ok(ScopeChain::new(version_scopes(row))?)
}

pub(super) fn file_scopes(tenant: Uuid, row: &file::Model) -> Vec<Scope> {
    owning_scopes(tenant, row.space_id, row.task_id, row.id)
}

fn owning_scopes(tenant: Uuid, space: Uuid, task: Uuid, file: Uuid) -> Vec<Scope> {
    vec![
        Scope {
            kind: ScopeKind::Tenant,
            id: tenant,
        },
        Scope {
            kind: ScopeKind::Space,
            id: space,
        },
        Scope {
            kind: ScopeKind::Record,
            id: task,
        },
        Scope {
            kind: ScopeKind::File,
            id: file,
        },
    ]
}

pub(super) fn version_scopes(row: &version::Model) -> Vec<Scope> {
    let mut scopes = owning_scopes(row.tenant_id, row.space_id, row.task_id, row.file_id);
    scopes.push(Scope {
        kind: ScopeKind::Version,
        id: row.id,
    });
    scopes
}

pub(super) async fn check_scopes<C: ConnectionTrait>(
    db: &C,
    row: &version::Model,
) -> Result<(), AgentFileError> {
    if let Some((code, erased_at)) = version_erasure(db, row).await? {
        let version = row
            .version_number
            .and_then(|n| u64::try_from(n).ok())
            .filter(|n| *n > 0);
        let tombstone_values = erased_values(version, erased_at);
        let tombstone = gone_line(&code, &tombstone_values);
        return Err(AgentFileError::VersionDeleted {
            tombstone,
            tombstone_code: Some(code),
            tombstone_values: Some(tombstone_values),
        });
    }
    Ok(())
}

fn store_target<'a>(at: Option<&FileAt<'a>>, store: &'a str) -> CallTarget<'a> {
    at.map_or(CallTarget::Object(TargetKind::File, store), |at| {
        CallTarget::Space(at.space)
    })
}

async fn read_report_store(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
) -> Result<(file::Model, version::Model), AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(report.at.as_ref(), report.store),
            async |handle| {
                if !caller.is_agent() {
                    let lookup = person_sign_in_lookup(caller)?;
                    state
                        .signed_in_person(handle.transaction(), lookup)
                        .await?
                        .ok_or(CallerError::SessionEnded)?;
                }
                let (task, parent, row) = checked_store(
                    OperationAccess::Read(handle),
                    caller,
                    report.at.as_ref(),
                    report.store,
                    StoreCheck::Report,
                )
                .await?;
                if row.completed_at.is_none() && row.refused_at.is_none() {
                    check_file_report((state, handle), &task, caller).await?;
                    check_report_name(&parent, &row)?;
                }
                Ok::<_, AgentFileError>((parent, row))
            },
        )
        .await
}

async fn read_store(
    state: &LibraryState,
    caller: &Caller,
    at: Option<FileAt<'_>>,
    store: &str,
) -> Result<(space_task::Model, file::Model, version::Model), AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(at.as_ref(), store),
            async |handle| {
                checked_store(
                    OperationAccess::Read(handle),
                    caller,
                    at.as_ref(),
                    store,
                    StoreCheck::Part,
                )
                .await
            },
        )
        .await
}

/// Refuses what a part's own write refuses, and a store whose task is no longer its agent's to report.
pub(super) async fn check_part_admission(
    state: &LibraryState,
    caller: &Caller,
    at: &FileAt<'_>,
    store: &str,
) -> Result<(), AgentFileError> {
    state
        .run_retrying_write(async |write| {
            let (task, _) = begin_part(write, caller, at, store).await?;
            check_file_report((write.state(), write.handle()), &task, caller).await?;
            write.finish_without_record();
            Ok(())
        })
        .await
}

/// Begins a part's write with every check of who may send it to this store.
async fn begin_part(
    write: &mut Write<'_>,
    caller: &Caller,
    at: &FileAt<'_>,
    store: &str,
) -> Result<(space_task::Model, version::Model), AgentFileError> {
    write
        .begin_operation(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(Some(at), store),
        )
        .await??;
    let (task, _, row) =
        checked_store(write.access(), caller, Some(at), store, StoreCheck::Part).await?;
    Ok((task, row))
}

#[derive(Clone, Copy)]
enum StoreCheck {
    Complete,
    Part,
    Report,
}

async fn checked_store(
    access: OperationAccess<'_>,
    caller: &Caller,
    at: Option<&FileAt<'_>>,
    store: &str,
    check: StoreCheck,
) -> Result<(space_task::Model, file::Model, version::Model), AgentFileError> {
    let action = if caller.is_agent() {
        caller.agent()?;
        TaskAction::CompleteAgentFile
    } else {
        match check {
            StoreCheck::Part => TaskAction::AddFile,
            StoreCheck::Complete | StoreCheck::Report => TaskAction::CompletePersonFile,
        }
    };
    let handle = access.handle();
    let tx = handle.transaction();
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let candidate = store_row(tx, caller, store).await?;
    let parent = file_parent(tx, candidate.file_id, false).await?;
    if let Some(at) = at {
        check_store_path(tx, caller, at, &parent).await?;
    }
    let own_task = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_id(&candidate.task_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let task_id = encode_task_id(own_task.random_id);
    let task = check_task(
        access,
        caller,
        TaskTarget {
            path_space: at.map(|at| at.space),
            task_id: &task_id,
        }
        .check(action),
    )
    .await
    .map_err(|error| match at {
        Some(_) => error.into(),
        None => unknown_file(error.into()),
    })?;
    check_store_owner(caller, &candidate)?;
    let (parent, row) = lock_store(
        handle,
        parent,
        candidate,
        matches!(check, StoreCheck::Complete),
    )
    .await?;
    check_scopes(tx, &row).await?;
    if let OperationAccess::Read(_) = access {
        preflight_store_hold(handle, &row).await?;
    }
    Ok((task, parent, row))
}

async fn lock_store(
    handle: OperationHandle<'_>,
    parent: file::Model,
    candidate: version::Model,
    completing: bool,
) -> Result<(file::Model, version::Model), AgentFileError> {
    let tx = handle.transaction();
    let lock = matches!(handle, OperationHandle::Write(..));
    let parent = if lock {
        file_parent(tx, parent.id, true).await?
    } else {
        parent
    };
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let row = if lock && completing && candidate.completed_at.is_none() {
        versions
            .lock_for_completion(&candidate, parent.latest_version)
            .await?
    } else {
        versions.by_id(candidate.id, lock).await?
    }
    .ok_or(AgentFileError::NotFound)?;
    Ok((parent, row))
}

fn person_store_sign_in(caller: &Caller) -> Result<Uuid, CallerError> {
    caller
        .person_sign_in_id
        .as_deref()
        .and_then(stored_id)
        .ok_or(CallerError::InvalidSession)
}

fn owns_person_store(caller: &Caller, row: &version::Model) -> bool {
    !caller.is_agent()
        && row.person_id == stored_id(caller.person_id())
        && person_store_sign_in(caller).is_ok_and(|id| row.person_sign_in_id == Some(id))
}

fn check_store_owner(caller: &Caller, row: &version::Model) -> Result<(), AgentFileError> {
    if caller.is_agent() && row.erased_at.is_some() {
        return Ok(());
    }
    match (caller.is_agent(), row.agent_id.is_some()) {
        (true, true) => Ok(()),
        (false, true) => Err(CallerError::AgentRequired.into()),
        (false, false) if owns_person_store(caller, row) => Ok(()),
        _ => Err(AgentFileError::NotFound),
    }
}

async fn check_store_path(
    tx: &DatabaseTransaction,
    caller: &Caller,
    at: &FileAt<'_>,
    parent: &file::Model,
) -> Result<(), AgentFileError> {
    let space = tenant_space(tx, caller, at.space).await?.0;
    let matches = match ItemRef::parse(KeyKind::File, at.file) {
        ItemRef::Id(id) => stored_id(id) == Some(parent.id),
        ItemRef::Key(number) => number == parent.number,
    };
    if space.id != parent.space_id || !matches {
        return Err(AgentFileError::NotFound);
    }
    Ok(())
}

async fn preflight_store_hold(
    handle: OperationHandle<'_>,
    row: &version::Model,
) -> Result<(), AgentFileError> {
    let holds = active_space_holds(handle.transaction(), [(row.tenant_id, row.space_id)]).await?;
    match holds.get(&row.space_id) {
        Some(hold) => Err(hold.refusal(handle.catalogs()).into()),
        None => Ok(()),
    }
}

async fn store_row(
    tx: &DatabaseTransaction,
    caller: &Caller,
    store: &str,
) -> Result<version::Model, AgentFileError> {
    let id = stored_id(store).ok_or(AgentFileError::NotFound)?;
    let tenant = require_stored_id(&caller.tenant_id)?;
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .by_id(id, false)
        .await?
        .filter(|row| row.tenant_id == tenant)
        .ok_or(AgentFileError::NotFound)
}

async fn file_parent(
    tx: &DatabaseTransaction,
    id: Uuid,
    lock: bool,
) -> Result<file::Model, AgentFileError> {
    let repo = AgentFileRepository::builder().connection(tx).build();
    let parent = if lock {
        repo.lock_by_id(id).await?
    } else {
        repo.by_id(id).await?
    };
    parent.ok_or(AgentFileError::NotFound)
}

async fn checked_content(
    handle: OperationHandle<'_>,
    caller: &Caller,
    at: FileAt<'_>,
    selected: Option<i64>,
) -> Result<(file::Model, version::Model), AgentFileError> {
    let parent = space_file_at(handle, caller, at).await?;
    let row = resolve_file_version(handle.transaction(), &parent, selected)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_scopes(handle.transaction(), &row).await?;
    Ok((parent, row))
}

async fn content_address(
    handle: OperationHandle<'_>,
    caller: &Caller,
    row: &file::Model,
    base: &str,
    suffix: &str,
) -> Result<String, AgentFileError> {
    let tenant = TenantRepository::builder()
        .connection(handle.transaction())
        .build()
        .by_id(&caller.tenant_id)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    Ok(format!(
        "{}/v1/namespaces/{}/spaces/{}/files/{}/{suffix}",
        base.trim_end_matches('/'),
        tenant.slug,
        row.space_id,
        row.id
    ))
}

fn part_open(row: &version::Model, offset: u64) -> Result<bool, AgentFileError> {
    if row.refused_at.is_some() {
        return Err(AgentFileError::StoreEnded);
    }
    if row.completed_at.is_some() {
        return Ok(false);
    }
    let now = now_millis()?;
    if stored_expires_at(row)? <= now {
        return Err(AgentFileError::StoreEnded);
    }
    if offset > received(row)? {
        return Err(AgentFileError::StoreIncomplete {
            received: received(row)?,
        });
    }
    Ok(offset == received(row)?)
}

fn ended_store_error(row: &version::Model, caller: &Caller, catalogs: &Catalogs) -> AgentFileError {
    let owns_refusal = row.agent_id.map_or_else(
        || owns_person_store(caller, row),
        |id| caller.agent_id() == Some(id),
    );
    if !owns_refusal {
        return AgentFileError::StoreEnded;
    }
    match (
        row.end_code.as_deref(),
        row.end_values.as_ref().and_then(Value::as_object),
    ) {
        (Some(SECRET_FOUND_CODE), Some(values)) => AgentFileError::SecretFound {
            detail: catalogs.stored(SECRET_FOUND_CODE, values),
        },
        (Some(SCAN_UNFINISHED_CODE), Some(values)) => AgentFileError::ScanUnfinished {
            detail: catalogs.stored(SCAN_UNFINISHED_CODE, values),
        },
        (Some(code), _) if code == AgentFileError::LargerThanDeclared.code() => {
            AgentFileError::LargerThanDeclared
        }
        _ => AgentFileError::StoreEnded,
    }
}

fn report_ready(
    row: &version::Model,
    caller: &Caller,
    catalogs: &Catalogs,
    sent: u64,
) -> Result<(), AgentFileError> {
    if row.refused_at.is_some() {
        return Err(ended_store_error(row, caller, catalogs));
    }
    if row.completed_at.is_some() {
        return Ok(());
    }
    part_open(row, received(row)?)?;
    if sent < received(row)? {
        return Err(AgentFileError::SentBelowReceived {
            received: received(row)?,
        });
    }
    if sent > received(row)? || sent < stored_declared_size(row)? {
        return Err(AgentFileError::StoreIncomplete {
            received: received(row)?,
        });
    }
    Ok(())
}

fn counted<'a>(
    body: ByteStream<'a>,
    remaining: u64,
    part_size: u64,
    overrun: Arc<OnceLock<Overrun>>,
) -> ByteStream<'a> {
    let limit = part_size.min(remaining);
    let mut received = 0;
    body.map(move |chunk| {
        let chunk = chunk?;
        received += chunk.len() as u64;
        if received > limit {
            let _ = overrun.set(if part_size < remaining {
                Overrun::Part
            } else {
                Overrun::Declared
            });
            return Err(StorageError::TooLarge { limit });
        }
        Ok(chunk)
    })
    .boxed()
}

async fn send_part(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    part: &StorePart<'_>,
    sealed: SealedPart,
) -> Result<StoreProgress, AgentFileError> {
    let (_, _, row) = read_store(state, caller, Some(part.at.clone()), part.store).await?;
    if !part_open(&row, part.offset)? {
        return Ok(StoreProgress::from_row(&row, received(&row)?));
    }
    let current = multipart(&row)?;
    let storage_key = stored_key(&row)?;
    let ours = if current.upload_id.is_none() {
        Some(streams.blobs.create_multipart(storage_key).await?)
    } else {
        None
    };
    let claimed = state
        .run_retrying_write(async |write| {
            claim_part(write, caller, part, &sealed, ours.as_ref()).await
        })
        .await;
    let adopted = claimed.as_ref().is_ok_and(|(_, adopted)| *adopted);
    if !adopted
        && let Some(ours) = &ours
        && let Err(error) = streams.blobs.abort(ours).await
    {
        tracing::warn!(%error, "unused multipart abort failed");
    }
    let (claim, _) = claimed?;
    let (upload, number) = match claim {
        Claim::Changed(received) => return Err(AgentFileError::PartChanged { received }),
        Claim::Progress(received) => return Ok(StoreProgress::from_row(&row, received)),
        Claim::Upload(upload, number) => (upload, number),
    };
    let receipt = streams
        .blobs
        .put_part(&upload, number, sealed.bytes.clone())
        .await?;
    state
        .run_retrying_write(async |write| commit_part(write, caller, part, &sealed, receipt).await)
        .await
}

async fn commit_part(
    write: &mut Write<'_>,
    caller: &Caller,
    part: &StorePart<'_>,
    sealed: &SealedPart,
    receipt: Part,
) -> Result<StoreProgress, AgentFileError> {
    let number = receipt.number;
    let (_, row) = begin_part(write, caller, &part.at, part.store).await?;
    if !part_open(&row, part.offset)? {
        write.finish_without_record();
        return Ok(StoreProgress::from_row(&row, received(&row)?));
    }
    let mut state = multipart(&row)?;
    if state
        .pending
        .as_ref()
        .is_some_and(|p| p.offset == part.offset && p.fingerprint == sealed.fingerprint)
    {
        state.parts.push(Receipt {
            number,
            tag: receipt.tag,
            size: sealed.plain_len,
        });
        state.pending = None;
        let mut updated = row.clone().into_active_model();
        updated.received = Set(Some((received(&row)? + sealed.plain_len) as i64));
        updated.multipart = Set(Some(
            serde_json::to_value(state).map_err(anyhow::Error::from)?,
        ));
        AgentFileVersionRepository::builder()
            .connection(write.transaction())
            .build()
            .update(updated)
            .await?;
        write.finish_without_record();
        return Ok(StoreProgress::from_row(
            &row,
            received(&row)? + sealed.plain_len,
        ));
    }
    write.finish_without_record();
    Ok(StoreProgress::from_row(&row, received(&row)?))
}

async fn claim_part(
    write: &mut Write<'_>,
    caller: &Caller,
    part: &StorePart<'_>,
    sealed: &SealedPart,
    ours: Option<&Upload>,
) -> Result<(Claim, bool), AgentFileError> {
    let (_, row) = begin_part(write, caller, &part.at, part.store).await?;
    write.finish_without_record();
    if !part_open(&row, part.offset)? {
        return Ok((Claim::Progress(received(&row)?), false));
    }
    let mut multipart = multipart(&row)?;
    // Differing ciphertext must never leave the server under the same key and frame nonce.
    if multipart
        .pending
        .as_ref()
        .is_some_and(|p| p.fingerprint != sealed.fingerprint)
    {
        return Ok((Claim::Changed(received(&row)?), false));
    }
    let adopted = multipart.upload_id.is_none();
    if adopted {
        multipart.upload_id = Some(ours.ok_or(StorageError::Corrupt)?.upload_id.clone());
    }
    let number = multipart
        .pending
        .as_ref()
        .map_or(multipart.parts.len() as u32 + 1, |p| p.number);
    multipart.pending = Some(Pending {
        offset: part.offset,
        number,
        size: sealed.plain_len,
        fingerprint: sealed.fingerprint,
    });
    let upload = Upload {
        location: stored_key(&row)?.to_owned(),
        upload_id: multipart.upload_id.clone().ok_or(StorageError::Corrupt)?,
    };
    let mut row = row.into_active_model();
    row.multipart = Set(Some(
        serde_json::to_value(multipart).map_err(anyhow::Error::from)?,
    ));
    AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row)
        .await?;
    Ok((Claim::Upload(upload, number), adopted))
}

pub(super) async fn end_scan_refusal(
    (state, streams): (&LibraryState, &FileStreams),
    caller: &Caller,
    report: &StoreReport<'_>,
    error: AgentFileError,
    fence: Option<ExtractFence>,
) -> Result<bool, AgentFileError> {
    let values = match &error {
        AgentFileError::SecretFound { detail } | AgentFileError::ScanUnfinished { detail } => {
            detail.values().map(Value::Object)
        }
        _ => None,
    };
    let refusal = (error.code(), values);
    let (row, ended_now) = if fence.is_some() && !caller.is_agent() {
        end_fenced_person_refusal(state, caller, report, refusal, fence).await?
    } else {
        state
            .run_retrying_write(async |write| {
                write
                    .begin_operation(
                        caller,
                        WriteOperation::RefuseAgentFile,
                        store_target(report.at.as_ref(), report.store),
                    )
                    .await??;
                end_scan_refusal_body(write, caller, report, refusal, fence).await
            })
            .await?
    };
    if row.completed_at.is_some() {
        return Ok(row.scanned == Some(true));
    }
    if (ended_now || row.refused_at.is_some())
        && let Some(storage_key) = row.storage_key.as_deref()
        && let Err(error) = streams.blobs.delete(storage_key).await
    {
        tracing::warn!(%error, "ended store deletion failed");
    }
    Err(if row.refused_at.is_some() {
        ended_store_error(&row, caller, &state.settings().catalogs)
    } else if fence.is_some() && !ended_now {
        AgentFileError::StoreEnded
    } else {
        error
    })
}

async fn end_fenced_person_refusal(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
    refusal: (&str, Option<Value>),
    fence: Option<ExtractFence>,
) -> Result<(version::Model, bool), AgentFileError> {
    crate::retry_stale_plan(
        || async {
            let mut current = caller.clone();
            for attempt in 0..=STALE_PLAN_RERUNS {
                let outcome = state
                    .run_write(async |write| {
                        let live = match begin_fenced_person_settlement(
                            write,
                            &current,
                            WriteOperation::RefuseAgentFile,
                            store_target(report.at.as_ref(), report.store),
                        )
                        .await?
                        {
                            Ok(live) => live,
                            Err(refreshed) => return Err(FencedStep::RefreshCaller(refreshed)),
                        };
                        end_scan_refusal_body(write, &live, report, refusal.clone(), fence)
                            .await
                            .map_err(FencedStep::Failed)
                    })
                    .await;
                match outcome {
                    Ok(done) => return Ok(done),
                    Err(FencedStep::RefreshCaller(refreshed)) if attempt < STALE_PLAN_RERUNS => {
                        current = refreshed;
                    }
                    Err(FencedStep::RefreshCaller(_)) => {
                        return Err(AgentFileError::Access(SpaceAccessError::StalePlan.into()));
                    }
                    Err(FencedStep::Failed(error)) => return Err(error),
                }
            }
            Err(AgentFileError::Access(SpaceAccessError::StalePlan.into()))
        },
        is_stale_plan,
    )
    .await
}

async fn end_scan_refusal_body(
    write: &mut Write<'_>,
    caller: &Caller,
    report: &StoreReport<'_>,
    refusal: (&str, Option<Value>),
    fence: Option<ExtractFence>,
) -> Result<(version::Model, bool), AgentFileError> {
    let (_, _, row) = checked_store(
        write.access(),
        caller,
        report.at.as_ref(),
        report.store,
        StoreCheck::Part,
    )
    .await?;
    if row.completed_at.is_some() || row.refused_at.is_some() {
        write.finish_without_record();
        return Ok((row, false));
    }
    if let Some(fence) = fence
        && !check_extract_fence(write.transaction(), row.id, fence).await?
    {
        write.finish_without_record();
        return Ok((row, false));
    }
    end_store(
        write,
        &row,
        &caller.tenant_id,
        refusal,
        WriteOperation::RefuseAgentFile,
    )
    .await?;
    Ok((row, true))
}

async fn end_oversized(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    part: &StorePart<'_>,
) -> Result<StoreProgress, AgentFileError> {
    let row = state
        .run_retrying_write(async |write| {
            write
                .begin_operation(
                    caller,
                    WriteOperation::RefuseAgentFile,
                    store_target(Some(&part.at), part.store),
                )
                .await??;
            let (_, _, row) = checked_store(
                write.access(),
                caller,
                Some(&part.at),
                part.store,
                StoreCheck::Part,
            )
            .await?;
            if row.completed_at.is_some() || row.refused_at.is_some() {
                write.finish_without_record();
                return Ok::<_, AgentFileError>(row);
            }
            end_store(
                write,
                &row,
                &caller.tenant_id,
                (AgentFileError::LargerThanDeclared.code(), None),
                WriteOperation::RefuseAgentFile,
            )
            .await?;
            Ok(row)
        })
        .await?;
    if row.completed_at.is_some() {
        return Ok(StoreProgress::from_row(&row, received(&row)?));
    }
    if row.refused_at.is_some()
        && row.end_code.as_deref() != Some(AgentFileError::LargerThanDeclared.code())
    {
        return Err(AgentFileError::StoreEnded);
    }
    if let Some(storage_key) = row.storage_key.as_deref()
        && let Err(error) = streams.blobs.delete(storage_key).await
    {
        tracing::warn!(%error, "ended store deletion failed");
    }
    Err(AgentFileError::LargerThanDeclared)
}

async fn finish_object(streams: &FileStreams, row: &version::Model) -> Result<(), AgentFileError> {
    let state = multipart(row)?;
    let storage_key = stored_key(row)?;
    let declared_size = stored_declared_size(row)?;
    let location = version_location(storage_key)?.ok_or(AgentFileError::NotFound)?;
    let header = ObjectHeader::from_bytes(&state.header)?;
    let result = if declared_size == 0 {
        let key = streams.keys.for_write(&scope_chain(row)?).await?;
        let sealed = seal_part(
            &key,
            &location,
            &header,
            PartBounds {
                offset: 0,
                object_len: 0,
            },
            stream::empty().boxed(),
        )
        .await?;
        streams.blobs.create(storage_key, sealed.bytes).await
    } else {
        let parts = state
            .parts
            .into_iter()
            .map(|p| Part {
                number: p.number,
                tag: p.tag,
            })
            .collect();
        streams
            .blobs
            .complete(
                &Upload {
                    location: storage_key.to_owned(),
                    upload_id: state.upload_id.ok_or(StorageError::Corrupt)?,
                },
                parts,
            )
            .await
    };
    if let Err(original) = result {
        let probe = read_header(streams, storage_key, header.as_bytes().len() as u64).await;
        match probe {
            Ok(bytes) if bytes == header.as_bytes() => return Ok(()),
            Err(error) => tracing::warn!(%error, "completed object probe failed"),
            Ok(_) => {}
        }
        return Err(original.into());
    }
    Ok(())
}

async fn end_store(
    write: &mut Write<'_>,
    row: &version::Model,
    tenant: &str,
    refusal: (&str, Option<Value>),
    operation: WriteOperation,
) -> Result<(), AgentFileError> {
    let mut model = row.clone().into_active_model();
    model.refused_at = Set(Some(stored_time(now_millis()?)?));
    model.end_code = Set(Some(refusal.0.to_owned()));
    model.end_values = Set(refusal.1);
    AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    RenderJobRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_extract_for_version(row.id)
        .await?;
    let origin = if operation == WriteOperation::EndAbandonedStores {
        StorageOrigin::EndAbandonedStores
    } else {
        StorageOrigin::Inline
    };
    write.settle_store(row.id, None, origin).await?;
    write.record_metadata(
        operation,
        tenant,
        vec![ended_store_refs(row)],
        BTreeMap::from([("store_id".to_owned(), json!(row.id))]),
    );
    Ok(())
}

async fn end_abandoned_store(
    write: &mut Write<'_>,
    now: SystemTime,
    after: Option<Uuid>,
) -> Result<Option<Uuid>, AgentFileError> {
    write.begin_server_operation_as(WriteOperation::EndAbandonedStores)?;
    let before = DateTime::<Utc>::from(now).fixed_offset();
    let tx = write.transaction();
    let repo = AgentFileVersionRepository::builder().connection(tx).build();
    let Some((id, tenant, parent)) = repo.expired_store(before, after).await? else {
        write.finish_without_record();
        return Ok(None);
    };
    let row = if lock_live_job_tenant(tx, tenant)
        .await
        .map_err(SpaceAccessError::from)?
        && AgentFileRepository::builder()
            .connection(tx)
            .build()
            .lock_by_id(parent)
            .await?
            .is_some()
    {
        repo.try_lock_expired_store(id, before).await?
    } else {
        None
    };
    let Some(row) = row else {
        write.finish_without_record();
        return Ok(Some(id));
    };
    // A deleted space can still have an unsettled reservation until its rows are purged.
    let space = SpaceRepository::builder()
        .connection(tx)
        .build()
        .by_id_including_deleted(row.space_id)
        .await?
        .ok_or(SpaceAccessError::NotFound)?;
    let tenant = tenant.to_string();
    open_locked_space(write, &tenant, &space, None, SpaceEntry::Other)?;
    end_store(
        write,
        &row,
        &tenant,
        (AgentFileError::StoreEnded.code(), None),
        WriteOperation::EndAbandonedStores,
    )
    .await?;
    Ok(Some(id))
}

#[derive(Clone, Debug)]
pub(super) struct PreparedText {
    pub(super) location: Location,
    pub(super) plain_size: u64,
    pub(super) hidden_runs: u64,
    pub(super) lines: Option<u64>,
}

pub(super) struct EncodedText {
    runs_len_be: [u8; file_scan::RUNS_LEN_BYTES],
    runs_json: Vec<u8>,
    raw_bytes: Vec<u8>,
    plain_size: u64,
    hidden_runs: u64,
    lines: Option<u64>,
}

pub(super) fn encode_text(
    extracted: file_scan::ExtractedText,
    count_lines: bool,
) -> Result<EncodedText, AgentFileError> {
    let hidden_runs = extracted.hidden_runs.len() as u64;
    let lines = count_lines.then(|| file_scan::text_line_count(&extracted.text));
    let (runs_len_be, runs_json) = file_scan::encode_runs_header(&extracted.hidden_runs)?;
    let raw_bytes = extracted.text.into_bytes();
    let plain_size = (file_scan::RUNS_LEN_BYTES as u64)
        .checked_add(runs_json.len() as u64)
        .and_then(|len| len.checked_add(raw_bytes.len() as u64))
        .ok_or(StorageError::Corrupt)?;
    Ok(EncodedText {
        runs_len_be,
        runs_json,
        raw_bytes,
        plain_size,
        hidden_runs,
        lines,
    })
}

pub(super) async fn write_sealed_text(
    streams: &FileStreams,
    row: &version::Model,
    location: Location,
    encoded: EncodedText,
) -> Result<PreparedText, AgentFileError> {
    let key = streams.keys.for_write(&scope_chain(row)?).await?;
    let plain = stream::iter([
        Ok(encoded.runs_len_be.to_vec().into()),
        Ok(encoded.runs_json.into()),
        Ok(encoded.raw_bytes.into()),
    ])
    .boxed();
    write_blob(
        streams.blobs.clone(),
        location.as_str(),
        seal(&key, &location, plain),
    )
    .await?;
    Ok(PreparedText {
        location,
        plain_size: encoded.plain_size,
        hidden_runs: encoded.hidden_runs,
        lines: encoded.lines,
    })
}

pub(super) fn version_location(value: &str) -> Result<Option<Location>, AgentFileError> {
    object_location(value, ObjectKind::Versions)
}

pub(super) fn text_location(value: &str) -> Result<Option<Location>, AgentFileError> {
    object_location(value, ObjectKind::Texts)
}

pub(super) fn object_location(
    value: &str,
    kind: ObjectKind,
) -> Result<Option<Location>, AgentFileError> {
    let expected = match kind {
        ObjectKind::Exports => "exports",
        ObjectKind::Renditions => "renditions",
        ObjectKind::Versions => "versions",
        ObjectKind::Texts => "texts",
        _ => return Ok(None),
    };
    let Some((prefix, object)) = value.rsplit_once('/') else {
        return Ok(None);
    };
    let Some((prefix, segment)) = prefix.rsplit_once('/') else {
        return Ok(None);
    };
    if segment != expected {
        return Ok(None);
    }
    let Some((prefix, tenant)) = prefix.rsplit_once('/') else {
        return Ok(None);
    };
    let Some((root, "tenants")) = prefix.rsplit_once('/') else {
        return Ok(None);
    };
    let (Ok(tenant), Ok(object)) = (tenant.parse(), object.parse()) else {
        return Ok(None);
    };
    let location = Location::new(
        &Root::new(root)?,
        &Scope {
            kind: ScopeKind::Tenant,
            id: tenant,
        },
        kind,
        object,
    )?;
    Ok((location.as_str() == value).then_some(location))
}

#[derive(Clone, Debug)]
struct PreparedVersion {
    hash: String,
    scanned: bool,
    extracted: Option<PreparedText>,
}

struct ScanInput<'a> {
    name: &'a str,
    row: &'a version::Model,
    bytes: ByteStream<'static>,
}

pub(super) async fn version_bytes(
    streams: &FileStreams,
    row: &version::Model,
) -> Result<ByteStream<'static>, AgentFileError> {
    let location = version_location(stored_key(row)?)?.ok_or(AgentFileError::NotFound)?;
    let key = streams.keys.for_read(&scope_chain(row)?).await?;
    content_bytes(streams, &key, &location, sealed_len(received(row)?), None).await
}

enum ByteCollector {
    All(Vec<u8>),
    PlainText(PlainTextBuffer),
}

impl ByteCollector {
    fn finish(self) -> Option<Vec<u8>> {
        match self {
            Self::All(bytes) => Some(bytes),
            Self::PlainText(buffer) => buffer.finish(),
        }
    }
}

async fn scan_and_prepare_text(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    report: &StoreReport<'_>,
    input: ScanInput<'_>,
) -> Result<PreparedVersion, AgentFileError> {
    let collector = if file_scan::is_named_inline(input.name) {
        ByteCollector::All(Vec::with_capacity(received(input.row)? as usize))
    } else {
        ByteCollector::PlainText(PlainTextBuffer::new())
    };
    let (collector, hash) = input
        .bytes
        .try_fold(
            (collector, Sha256::new()),
            |(mut collector, mut hash), chunk| async move {
                hash.update(&chunk);
                match &mut collector {
                    ByteCollector::All(all) => all.extend_from_slice(&chunk),
                    ByteCollector::PlainText(buffer) => buffer.push(&chunk),
                }
                Ok((collector, hash))
            },
        )
        .await?;
    let Some(bytes) = collector.finish() else {
        return Ok(PreparedVersion {
            hash: hash.finish_hex(),
            scanned: false,
            extracted: None,
        });
    };
    let name = input.name.to_owned();
    let files = state.settings().core.files;
    let outcome = spawn_blocking(move || file_scan::scan_and_extract(&name, &bytes, &files))
        .await
        .map_err(anyhow::Error::from)?;
    let (scanned, extracted) = if let Some(error) = outcome.verdict.refusal(input.name) {
        (
            end_scan_refusal((state, streams), caller, report, error, None).await?,
            None,
        )
    } else if let Some(text) = outcome.extracted {
        (
            true,
            write_texts_object(
                state,
                streams,
                &caller.tenant_id,
                (input.row, input.name),
                text,
            )
            .await?,
        )
    } else {
        (false, None)
    };
    Ok(PreparedVersion {
        hash: hash.finish_hex(),
        scanned,
        extracted,
    })
}

pub(super) fn new_extract_report<'a>(
    report: StoreReport<'a>,
    reported_at: i64,
    attempt_id: Uuid,
    (hash, extracted): (String, Option<PreparedText>),
) -> PreparedReport<'a> {
    PreparedReport {
        report,
        reported_at,
        content: Some(PreparedVersion {
            hash,
            scanned: true,
            extracted,
        }),
        attempt_id: Some(attempt_id),
    }
}

pub(super) async fn write_texts_object(
    state: &LibraryState,
    streams: &FileStreams,
    tenant_id: &str,
    (row, name): (&version::Model, &str),
    extracted: file_scan::ExtractedText,
) -> Result<Option<PreparedText>, AgentFileError> {
    let count_lines = file_scan::is_own_text(file_scan::classify_file_kind(name));
    let encoded = encode_text(extracted, count_lines)?;
    let location = Location::new(
        &streams.root,
        &Scope {
            kind: ScopeKind::Tenant,
            id: require_stored_id(tenant_id)?,
        },
        ObjectKind::Texts,
        Uuid::now_v7(),
    )?;
    let reserved = state
        .run_write(async |write| reserve_extracted_text(write, tenant_id, row, &location).await)
        .await?;
    if !reserved {
        return Ok(None);
    }
    Ok(Some(
        write_sealed_text(streams, row, location, encoded).await?,
    ))
}

async fn reserve_extracted_text(
    write: &mut Write<'_>,
    tenant_id: &str,
    candidate: &version::Model,
    location: &Location,
) -> Result<bool, AgentFileError> {
    write.begin_server_operation_as(WriteOperation::CompleteAgentFile)?;
    lock_tenant_for_write(write.transaction(), tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    file_parent(write.transaction(), candidate.file_id, true).await?;
    let row = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(candidate.id, true)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_scopes(write.transaction(), &row).await?;
    open_space(write, row.space_id, SpaceEntry::Other).await?;
    let live = part_open(&row, received(&row)?)?;
    if live {
        let now = purge_time(write.transaction()).await?;
        let expires = SystemTime::from(now) + write.state().settings().core.files.prepared_text;
        record_bytes_many(
            write.transaction(),
            from_ref(location),
            PurgeClass::Hour,
            expires,
            now,
        )
        .await?;
    }
    write.finish_without_record();
    Ok(live)
}

pub(super) fn scanned_text_ref(
    row: &version::Model,
) -> Result<Option<FileTextRef>, AgentFileError> {
    if row.scanned != Some(true) {
        return Ok(None);
    }
    let key = row
        .text_storage_key
        .as_deref()
        .ok_or(StorageError::Corrupt)?;
    let location = text_location(key)?.ok_or(StorageError::Corrupt)?;
    let size = u64::try_from(row.text_size.ok_or(StorageError::Corrupt)?)
        .map_err(|_| StorageError::Corrupt)?;
    Ok(Some((location, size, scope_chain(row)?)))
}

async fn read_texts_object(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    plain_size: u64,
    text_limit: usize,
) -> Result<file_scan::RenderedAgentText, AgentFileError> {
    if plain_size <= TEXTS_READ_WHOLE {
        read_texts_inline(streams, key, location, plain_size, text_limit).await
    } else {
        read_texts_ranged(streams, key, location, plain_size, text_limit).await
    }
}

async fn read_texts_inline(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    plain_size: u64,
    text_limit: usize,
) -> Result<file_scan::RenderedAgentText, AgentFileError> {
    let bytes = collect_stream(
        content_bytes(streams, key, location, sealed_len(plain_size), None).await?,
        plain_size as usize,
    )
    .await?;
    if bytes.len() as u64 != plain_size {
        return Err(StorageError::Corrupt.into());
    }
    let runs_len = file_scan::parse_runs_len(&bytes)?;
    let runs_end = usize::try_from(
        (file_scan::RUNS_LEN_BYTES as u64)
            .checked_add(runs_len)
            .ok_or(StorageError::Corrupt)?,
    )
    .map_err(|_| StorageError::Corrupt)?;
    let runs = file_scan::parse_runs_json(
        bytes
            .get(file_scan::RUNS_LEN_BYTES..runs_end)
            .ok_or(StorageError::Corrupt)?,
    )?;
    let raw_text = str::from_utf8(bytes.get(runs_end..).ok_or(StorageError::Corrupt)?)
        .map_err(|_| StorageError::Corrupt)?;
    file_scan::render_agent_text(raw_text, &runs, text_limit)
}

async fn read_texts_ranged(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    plain_size: u64,
    text_limit: usize,
) -> Result<file_scan::RenderedAgentText, AgentFileError> {
    let sealed = sealed_len(plain_size);
    let (runs, text_offset) = read_texts_runs(streams, key, location, plain_size).await?;
    let raw_len = plain_size - text_offset;
    let merged = file_scan::merged_hidden_spans(&runs, raw_len)?;
    let plan = file_scan::visible_read_plan(&merged, raw_len, FRAME_LEN as u64, text_limit);
    let mut chunks = Vec::with_capacity(plan.ranges.len());
    for range in &plan.ranges {
        let bytes = collect_stream(
            content_bytes(
                streams,
                key,
                location,
                sealed,
                Some(text_offset + range.start..text_offset + range.end),
            )
            .await?,
            (range.end - range.start) as usize,
        )
        .await?;
        if bytes.len() as u64 != range.end - range.start {
            return Err(StorageError::Corrupt.into());
        }
        chunks.push((range.start, bytes));
    }
    file_scan::render_ranged_chunks(
        &chunks,
        &merged,
        plan.total_stripped_bytes,
        runs.len() as u64,
        text_limit,
    )
}

/// A `texts` object's hidden runs and where its raw text starts.
async fn read_texts_runs(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    plain_size: u64,
) -> Result<(Vec<TextHiddenRun>, u64), AgentFileError> {
    let sealed = sealed_len(plain_size);
    let first_end = (FRAME_LEN as u64).min(plain_size);
    let first = collect_stream(
        content_bytes(streams, key, location, sealed, Some(0..first_end)).await?,
        first_end as usize,
    )
    .await?;
    let text_offset = texts_offset(&first, plain_size)?;
    let runs_bytes = read_runs_bytes(streams, (key, location, sealed), &first, text_offset).await?;
    Ok((file_scan::parse_runs_json(&runs_bytes)?, text_offset))
}

/// Where the raw text starts in a `texts` object of `plain_size` bytes that begins with `prefix`.
fn texts_offset(prefix: &[u8], plain_size: u64) -> Result<u64, AgentFileError> {
    let text_offset = (file_scan::RUNS_LEN_BYTES as u64)
        .checked_add(file_scan::parse_runs_len(prefix)?)
        .ok_or(StorageError::Corrupt)?;
    if text_offset > plain_size {
        return Err(StorageError::Corrupt.into());
    }
    Ok(text_offset)
}

/// The start of a `texts` object's raw text, that text's whole length and the hidden runs that begin in that start.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TextsPrefix {
    pub kept: Vec<u8>,
    pub len: u64,
    pub runs: Vec<TextHiddenRun>,
}

/// A `texts` object's raw byte stream, that stream's and the whole text's length, and its hidden runs.
pub(super) struct TextsStream {
    pub bytes: ByteStream<'static>,
    pub len: u64,
    pub asked: u64,
    pub runs: TextRuns,
}

/// Reads a `texts` object's header and opens its hidden runs and up to `limit` bytes of its raw text.
pub(super) async fn read_texts_stream(
    streams: &FileStreams,
    key: &ScopeKey,
    (location, plain_size): (&Location, u64),
    limit: Option<u64>,
) -> Result<TextsStream, AgentFileError> {
    let sealed = sealed_len(plain_size);
    let header_end = (file_scan::RUNS_LEN_BYTES as u64).min(plain_size);
    let header = collect_stream(
        content_bytes(streams, key, location, sealed, Some(0..header_end)).await?,
        header_end as usize,
    )
    .await?;
    let text_offset = texts_offset(&header, plain_size)?;
    let len = plain_size - text_offset;
    let asked = limit.map_or(len, |keep| len.min(keep));
    let range = file_scan::RUNS_LEN_BYTES as u64..text_offset;
    let runs = TextRuns {
        frames: content_bytes(streams, key, location, sealed, Some(range)).await?,
        pending: Vec::new(),
    };
    let bytes = if asked == 0 {
        stream::empty().boxed()
    } else {
        let range = text_offset..text_offset + asked;
        content_bytes(streams, key, location, sealed, Some(range)).await?
    };
    Ok(TextsStream {
        bytes,
        len,
        asked,
        runs,
    })
}

/// Reads at most the first `keep` bytes of a `texts` object's raw text and the hidden runs that begin in them.
pub(super) async fn read_texts_prefix(
    streams: &FileStreams,
    key: &ScopeKey,
    (location, plain_size): (&Location, u64),
    keep: u64,
) -> Result<TextsPrefix, AgentFileError> {
    let mut texts = read_texts_stream(streams, key, (location, plain_size), Some(keep)).await?;
    let runs = texts.runs.before(texts.asked).await?;
    let cap = usize::try_from(texts.asked).unwrap_or(usize::MAX);
    let kept = collect_stream(texts.bytes, cap).await?;
    if kept.len() as u64 != texts.asked {
        return Err(StorageError::Corrupt.into());
    }
    Ok(TextsPrefix {
        kept,
        len: texts.len,
        runs,
    })
}

/// A `texts` object's hidden runs, stored in order of their start, read a frame at a time.
pub(super) struct TextRuns {
    frames: ByteStream<'static>,
    pending: Vec<u8>,
}

impl TextRuns {
    /// Adds stored runs to `runs` until its last starts at or after `offset`, or none are left.
    pub(super) async fn read_through(
        &mut self,
        runs: &mut Vec<TextHiddenRun>,
        offset: u64,
    ) -> Result<(), AgentFileError> {
        while runs.last().is_none_or(|run| run.start < offset) {
            let Some(frame) = self.frames.try_next().await? else {
                if !matches!(self.pending.as_slice(), b"]" | b"[]") {
                    return Err(StorageError::Corrupt.into());
                }
                break;
            };
            self.pending.extend_from_slice(&frame);
            let whole = self.pending.iter().rposition(|&byte| byte == b'}');
            let whole = whole.map_or(0, |at| at + 1);
            for run in file_scan::parse_run_entries(&self.pending[..whole]) {
                runs.push(run?);
            }
            self.pending.drain(..whole);
        }
        Ok(())
    }

    /// The runs starting before `keep`, so a long file's later runs are never held.
    async fn before(&mut self, keep: u64) -> Result<Vec<TextHiddenRun>, AgentFileError> {
        let mut runs = Vec::new();
        self.read_through(&mut runs, keep).await?;
        runs.truncate(runs.partition_point(|run| run.start < keep));
        Ok(runs)
    }
}

async fn read_runs_bytes(
    streams: &FileStreams,
    (key, location, sealed): (&ScopeKey, &Location, u64),
    first: &[u8],
    text_offset: u64,
) -> Result<Vec<u8>, AgentFileError> {
    if text_offset <= first.len() as u64 {
        return Ok(first[file_scan::RUNS_LEN_BYTES..text_offset as usize].to_vec());
    }
    let runs_len = (text_offset - file_scan::RUNS_LEN_BYTES as u64) as usize;
    collect_stream(
        content_bytes(
            streams,
            key,
            location,
            sealed,
            Some(file_scan::RUNS_LEN_BYTES as u64..text_offset),
        )
        .await?,
        runs_len,
    )
    .await
}

fn stored_key(row: &version::Model) -> Result<&str, AgentFileError> {
    row.storage_key.as_deref().ok_or(AgentFileError::NotFound)
}

fn stored_name(row: &file::Model) -> Result<&str, AgentFileError> {
    row.file_name.as_deref().ok_or(AgentFileError::NotFound)
}

fn stored_declared_size(row: &version::Model) -> Result<u64, AgentFileError> {
    row.declared_size
        .map(|size| size as u64)
        .ok_or(AgentFileError::NotFound)
}

fn stored_expires_at(row: &version::Model) -> Result<i64, AgentFileError> {
    row.expires_at
        .map(wire_time)
        .ok_or(AgentFileError::NotFound)
}

fn received(row: &version::Model) -> Result<u64, AgentFileError> {
    Ok(row.received.ok_or(StorageError::Corrupt)? as u64)
}

pub(super) async fn collect_stream(
    stream: ByteStream<'static>,
    cap: usize,
) -> Result<Vec<u8>, AgentFileError> {
    Ok(stream
        .try_fold(Vec::with_capacity(cap), |mut all, chunk| async move {
            all.extend_from_slice(&chunk);
            Ok(all)
        })
        .await?)
}
