use std::collections::HashSet;
use std::fmt::{self, Debug, Formatter};
use std::ops::Range;
use std::str;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Utc};
use futures_util::{FutureExt, StreamExt, TryStreamExt, future::BoxFuture, stream};
use lorebay_jobs::{Job, JobContext, ProcessRole, RunMode, every};
use lorebay_storage::{
    ByteStream, ErasureCause, FRAME_LEN, KeyRange, Location, LocationOwner, ObjectHeader,
    ObjectKind, Part, PartBounds, PurgeClass, PurgeFunction, PurgeRequest, PurgeStep, Root, Scope,
    ScopeChain, ScopeKey, ScopeKind, SealedPart, StorageError, Upload, covering_tombstones,
    lock_scope_for_publish, open, open_range, record_bytes, seal, seal_part, sealed_len,
    take_bytes, write as write_blob,
};
use lorebay_types::Clock;
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, IntoActiveModel, Set};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::task::spawn_blocking;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_files::{SCAN_UNFINISHED_CODE, SECRET_FOUND_CODE};
use super::agent_files::{
    agent_file_refs, completed, completed_file, insert_registration, record_file_work,
};
use super::file_scan::{self, ScanPath};
use super::id::encode_task_id;
use super::key::{ItemRef, KeyKind, format_key};
use super::space_access::{READ_ROLES, SpaceAccessError, check_space, tenant_space};
use super::space_files::{AgentFileDetail, file_detail};
use super::space_state::{SpaceEntry, open_space};
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::task_access::{TaskAccessError, TaskAction, check_file_report, check_task};
use super::tenants::lock_live_job_tenant;
use super::time::now_millis;
use crate::entity::{space_agent_file as file, space_task};
use crate::operation::OperationAccess;
use crate::repository::active_space_holds;
use crate::repository::{AgentFileRepository, TenantRepository};
use crate::{
    AgentFileCompleted, AgentFileError, CallTarget, Caller, FileStreams, INLINE_STORE_LIMIT,
    LibraryState, NewAgentFile, OperationHandle, PART_MIN_SIZE, PART_SIZE_LIMIT, STORE_SIZE_LIMIT,
    TargetKind, TaskTarget, Write, WriteOperation, lock_tenant_for_write,
};

// A multipart write must finish before the one-day lifecycle and local orphan cleanup.
pub(crate) const STORE_LIFETIME: Duration = Duration::from_secs(24 * 3600);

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
    scanned: bool,
    extracted: Option<PreparedText>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileRead {
    #[serde(flatten)]
    pub detail: AgentFileDetail,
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
    pub version: Option<u64>,
}

#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AgentFileStore {
    pub id: String,
    pub key: String,
    #[serde(skip_serializing)]
    pub space_id: String,
    pub upload: String,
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
    pub received: u64,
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
        Box::pin(every(context, STORE_SWEEP_INTERVAL, async move || {
            let context = tick.clone();
            let clock = clock.clone();
            let state = context
                .parts()
                .get::<LibraryState>()
                .ok_or_else(|| anyhow::anyhow!("Core state is missing"))?;
            while !context.is_stopping() {
                let more = context
                    .step(
                        state
                            .run_write(async |write| end_abandoned_store(write, clock.now()).await),
                    )
                    .await?;
                if !more {
                    break;
                }
            }
            Ok(())
        }))
    }
}

/// Begins a declared-size store; no blob call runs in the caller's write.
pub async fn start_agent_file_store(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    target: TaskTarget<'_>,
    input: NewAgentFileStore,
) -> Result<AgentFileStore, AgentFileError> {
    if input.size > STORE_SIZE_LIMIT {
        return Err(AgentFileError::FileTooLarge);
    }
    write
        .begin_operation(caller, WriteOperation::RegisterAgentFile, target.into())
        .await??;
    caller.agent()?;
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
    let expires = SystemTime::now() + STORE_LIFETIME;
    let multipart = Multipart::new()?;
    let store = file::ActiveModel {
        id: Set(id),
        storage_key: Set(Some(location.as_str().to_owned())),
        declared_size: Set(Some(input.size as i64)),
        received: Set(0),
        expires_at: Set(Some(DateTime::<Utc>::from(expires).fixed_offset())),
        multipart: Set(Some(
            serde_json::to_value(multipart).map_err(anyhow::Error::from)?,
        )),
        ..Default::default()
    };
    let (row, task_title, removed) =
        insert_registration(write, caller, target, input.file, store).await?;
    check_scopes(write.transaction(), caller, &row).await?;
    record_bytes(write.transaction(), &location, PurgeClass::Hour, expires).await?;
    let mut answer = store_answer(
        write.handle(),
        caller,
        &row,
        &write.state().settings().authorization_server,
        task_title,
    )
    .await?;
    answer.removed = removed;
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
                handle
                    .check_live_tenant(&caller.tenant_id)
                    .await
                    .map_err(SpaceAccessError::from)?;
                let (row, task) = AgentFileRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(&caller.tenant_id, file_id, false)
                    .await?
                    .filter(|(row, _)| row.link_address.is_none())
                    .ok_or(AgentFileError::NotFound)?;
                check_space(
                    OperationAccess::Read(handle),
                    caller,
                    &row.space_id.to_string(),
                    READ_ROLES,
                )
                .await
                .map_err(|error| unknown_file(error.into()))?;
                check_scopes(handle.transaction(), caller, &row).await?;
                if row.completed_at.is_some() {
                    return Ok(StartedAgentFile::Completed(
                        completed(
                            handle.transaction(),
                            row,
                            encode_task_id(task.random_id),
                            task.title,
                        )
                        .await?,
                    ));
                }
                if row.refused_at.is_some() {
                    return Err(ended_store_error(&row, caller));
                }
                part_open(&row, row.received as u64)?;
                let store = store_answer(
                    handle,
                    caller,
                    &row,
                    &state.settings().authorization_server,
                    task.title,
                )
                .await?;
                Ok(StartedAgentFile::Open(store))
            },
        )
        .await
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
    let (_, row) = read_store(state, caller, Some(part.at.clone()), part.store).await?;
    if !part_open(&row, part.offset)? || first.is_none() {
        return Ok(StoreProgress {
            received: row.received as u64,
        });
    }
    let multipart = multipart(&row)?;
    let declared_size = stored_declared_size(&row)?;
    let location = version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    let key = streams.keys.for_write(&scope_chain(caller, &row)?).await?;
    let overrun = Arc::new(OnceLock::new());
    let body = stream::iter(first.map(Ok)).chain(body).boxed();
    let sealed = seal_part(
        &key,
        &location,
        &ObjectHeader::from_bytes(&multipart.header)?,
        PartBounds {
            offset: part.offset,
            object_len: declared_size,
        },
        counted(body, declared_size, part.offset, overrun.clone()),
    )
    .await;
    match overrun.get() {
        Some(Overrun::Declared) => return end_oversized(state, streams, caller, &part).await,
        Some(Overrun::Part) => return Err(AgentFileError::PartTooLarge),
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
        .run_write(async |write| complete_agent_file(write, caller, prepared).await)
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
    let row = read_report_store(state, caller, &report).await?;
    report_ready(&row, caller, report.sent)?;
    let mut scanned = row.scanned;
    let mut extracted = None;
    if row.completed_at.is_none() {
        finish_object(streams, caller, &row).await?;
        if matches!(file_scan::scan_path(stored_name(&row)?), ScanPath::Inline) {
            (scanned, extracted) =
                scan_and_prepare_text(state, streams, caller, &report, &row).await?;
        }
    }
    Ok(PreparedReport {
        report,
        reported_at,
        scanned,
        extracted,
    })
}

/// Publishes a prepared report's version; a completed store answers the same file and writes nothing.
pub async fn complete_agent_file(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: PreparedReport<'_>,
) -> Result<AgentFileCompleted, AgentFileError> {
    let PreparedReport {
        report,
        reported_at,
        scanned,
        extracted,
    } = prepared;
    write
        .begin_operation(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(report.at.as_ref(), report.store),
        )
        .await??;
    let (mut task, row) =
        checked_store(write.access(), caller, report.at.as_ref(), report.store).await?;
    report_ready(&row, caller, report.sent)?;
    check_scopes(write.transaction(), caller, &row).await?;
    if row.completed_at.is_some() {
        write.finish_without_record();
        return completed(
            write.transaction(),
            row,
            encode_task_id(task.random_id),
            task.title,
        )
        .await;
    }
    check_file_report(write.transaction(), &task, caller).await?;
    let location = version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    lock_scope_for_publish(write.transaction(), &scope_chain(caller, &row)?).await?;
    if !take_bytes(write.transaction(), &location).await? {
        return Err(AgentFileError::StoreEnded);
    }
    super::task_leases::renew(write, caller, &mut task).await?;
    let id = row.id;
    let size = row.received;
    let refs = agent_file_refs(&row);
    let time = reported_at.max(wire_time(task.last_activity_at));
    let row = persist_completed_file(write.transaction(), row, scanned, time, extracted).await?;
    let task_id = encode_task_id(task.random_id);
    let title = record_file_work(write, task, time).await?;
    write.settle_store(id, Some(size as u64)).await?;
    write.record(
        WriteOperation::CompleteAgentFile,
        &caller.tenant_id,
        vec![refs],
    );
    completed(write.transaction(), row, task_id, title).await
}

async fn persist_completed_file(
    transaction: &DatabaseTransaction,
    row: file::Model,
    scanned: bool,
    time: i64,
    extracted: Option<PreparedText>,
) -> Result<file::Model, AgentFileError> {
    let size = row.received;
    let mut row = row.into_active_model();
    if let Some(extracted) = extracted {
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
            .map_err(|_| AgentFileError::FileTooLarge)?);
    }
    row.size = Set(Some(size));
    row.scanned = Set(scanned);
    row.completed_at = Set(Some(stored_time(time)?));
    row.multipart = Set(None);
    Ok(AgentFileRepository::builder()
        .connection(transaction)
        .build()
        .update(row)
        .await?)
}

/// Checks the caller and covering tombstones on every whole or range read.
pub async fn read_agent_file_content(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    read: FileContentRead<'_>,
) -> Result<AgentFileContent, AgentFileError> {
    let row = read_content_row(state, caller, read.space, read.key).await?;
    if read
        .version
        .is_some_and(|version| version != super::space_files::CURRENT_FILE_VERSION)
    {
        return Err(AgentFileError::NotFound);
    }
    let file_name = stored_name(&row)?.to_owned();
    let location = version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    let key = streams.keys.for_read(&scope_chain(caller, &row)?).await?;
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
pub fn file_purge_functions() -> Vec<Arc<dyn PurgeFunction>> {
    vec![Arc::new(FilePurge)]
}

/// Returns a file's authenticated content address by its ID alone, without opening the key or blob; one in no space the caller can read is `NotFound`.
pub async fn get_agent_file_download(
    state: &LibraryState,
    caller: &Caller,
    file_id: &str,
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
                let space = AgentFileRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .space_of(&caller.tenant_id, file_id)
                    .await?
                    .ok_or(AgentFileError::NotFound)?;
                let row = checked_content(handle, caller, &space.to_string(), file_id)
                    .await
                    .map_err(unknown_file)?;
                let download = content_address(
                    handle,
                    caller,
                    &row,
                    &state.settings().authorization_server,
                    "content",
                )
                .await?;
                Ok(AgentFileDownload { download })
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
    let (mut detail, download, text_ref) = state
        .run_read(
            caller,
            "get_file",
            CallTarget::Object(TargetKind::File, file_id),
            async |handle| read_agent_file_record(state, handle, caller, file_id, version).await,
        )
        .await?;
    if let Some((location, plain_size, chain)) = text_ref {
        let key = streams.keys.for_read(&chain).await?;
        let rendered = read_texts_object(streams, &key, &location, plain_size).await?;
        detail.file.file.text = Some(rendered.text);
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
) -> Result<
    (
        AgentFileDetail,
        Option<String>,
        Option<(Location, u64, ScopeChain)>,
    ),
    AgentFileError,
> {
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
    let row = completed_file(
        handle,
        caller,
        &space.to_string(),
        ItemRef::parse(KeyKind::File, file_id),
    )
    .await
    .map_err(unknown_file)?;
    if row.link_address.is_some() {
        if version.is_some() {
            return Err(AgentFileError::NotFound);
        }
        let detail = file_detail(handle.transaction(), &caller.tenant_id, row).await?;
        return Ok((detail, None, None));
    }
    version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    check_scopes(handle.transaction(), caller, &row).await?;
    if version.unwrap_or(1) != 1 {
        return Err(AgentFileError::NotFound);
    }
    let text_ref = scanned_text_ref(caller, &row)?;
    let download = content_address(
        handle,
        caller,
        &row,
        &state.settings().authorization_server,
        "content",
    )
    .await?;
    let detail = file_detail(handle.transaction(), &caller.tenant_id, row).await?;
    Ok((detail, Some(download), text_ref))
}

async fn store_answer(
    handle: OperationHandle<'_>,
    caller: &Caller,
    row: &file::Model,
    base: &str,
    task_title: String,
) -> Result<AgentFileStore, AgentFileError> {
    let id = row.id;
    Ok(AgentFileStore {
        removed: Vec::new(),
        id: id.to_string(),
        key: format_key(KeyKind::File, row.number),
        space_id: row.space_id.to_string(),
        upload: format!(
            "{}?store={id}",
            content_address(handle, caller, row, base, "upload").await?
        ),
        declared_size: stored_declared_size(row)?,
        received: row.received as u64,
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

const STORE_SWEEP_INTERVAL: Duration = Duration::from_secs(3600);
const PURGE_FILES_LIMIT: u64 = 1000;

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
struct FilePurge;

impl LocationOwner for FileLocations {
    fn names<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>> {
        async move {
            Ok(AgentFileRepository::builder()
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
        ScopeKind::Tenant
    }
    fn cause(&self) -> ErasureCause {
        ErasureCause::Deletion
    }
    fn split<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _scope: &'a Scope,
        _after: Option<&'a str>,
        _limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async { Ok(Vec::new()) }.boxed()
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
            let repo = AgentFileRepository::builder().connection(tx).build();
            let rows = repo
                .tenant_files(
                    request.scope.id,
                    request.from,
                    request.to,
                    PURGE_FILES_LIMIT,
                )
                .await
                .map_err(storage_db)?;
            let query = Query::select()
                .expr_as(Expr::current_timestamp(), Alias::new("now"))
                .to_owned();
            let now: DateTime<Utc> = tx
                .query_one(&query)
                .await
                .map_err(storage_db)?
                .ok_or(StorageError::Corrupt)?
                .try_get("", "now")
                .map_err(storage_db)?;
            // Every location needs its own durable bytes row before this batch deletes its owners.
            for row in &rows {
                schedule_deleted_file_purge(tx, row, request.class, now.into())
                    .await
                    .map_err(|error| StorageError::Other(error.into()))?;
            }
            let file_ids: Vec<Uuid> = rows.iter().map(|row| row.id).collect();
            crate::repository::TaskResultDeliverableRepository::builder()
                .connection(tx)
                .build()
                .delete_for_files(&file_ids)
                .await
                .map_err(storage_db)?;
            repo.delete_ids(file_ids).await.map_err(storage_db)?;
            Ok(PurgeStep {
                done: rows.len() < PURGE_FILES_LIMIT as usize,
                last_key: rows.last().map(|row| row.id.to_string()),
            })
        }
        .boxed()
    }
}

fn storage_db(error: sea_orm::DbErr) -> StorageError {
    StorageError::Other(error.into())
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

fn multipart(row: &file::Model) -> Result<Multipart, AgentFileError> {
    serde_json::from_value(row.multipart.clone().ok_or(StorageError::Corrupt)?)
        .map_err(|error| AgentFileError::Internal(error.into()))
}

fn scope_chain(caller: &Caller, row: &file::Model) -> Result<ScopeChain, AgentFileError> {
    Ok(ScopeChain::new(file_scopes(
        require_stored_id(&caller.tenant_id)?,
        row,
    ))?)
}

pub(super) fn file_scopes(tenant: Uuid, row: &file::Model) -> Vec<Scope> {
    vec![
        Scope {
            kind: ScopeKind::Tenant,
            id: tenant,
        },
        Scope {
            kind: ScopeKind::Space,
            id: row.space_id,
        },
        Scope {
            kind: ScopeKind::Record,
            id: row.task_id,
        },
        Scope {
            kind: ScopeKind::File,
            id: row.id,
        },
    ]
}

async fn check_scopes<C: ConnectionTrait>(
    db: &C,
    caller: &Caller,
    row: &file::Model,
) -> Result<(), AgentFileError> {
    if !covering_tombstones(db, &file_scopes(require_stored_id(&caller.tenant_id)?, row))
        .await?
        .is_empty()
    {
        return Err(AgentFileError::VersionDeleted);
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
) -> Result<file::Model, AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(report.at.as_ref(), report.store),
            async |handle| {
                let (task, row) = checked_store(
                    OperationAccess::Read(handle),
                    caller,
                    report.at.as_ref(),
                    report.store,
                )
                .await?;
                if row.completed_at.is_none() && row.refused_at.is_none() {
                    check_file_report(handle.transaction(), &task, caller).await?;
                }
                Ok::<_, AgentFileError>(row)
            },
        )
        .await
}

async fn read_store(
    state: &LibraryState,
    caller: &Caller,
    at: Option<FileAt<'_>>,
    store: &str,
) -> Result<(space_task::Model, file::Model), AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(at.as_ref(), store),
            async |handle| {
                checked_store(OperationAccess::Read(handle), caller, at.as_ref(), store).await
            },
        )
        .await
}

async fn checked_store(
    access: OperationAccess<'_>,
    caller: &Caller,
    at: Option<&FileAt<'_>>,
    store: &str,
) -> Result<(space_task::Model, file::Model), AgentFileError> {
    caller.agent()?;
    let handle = access.handle();
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let repo = AgentFileRepository::builder()
        .connection(handle.transaction())
        .build();
    let (row, own_task) = repo
        .by_id(&caller.tenant_id, store, false)
        .await?
        .filter(|(row, _)| row.link_address.is_none())
        .ok_or(AgentFileError::NotFound)?;
    if let Some(at) = at {
        let space = tenant_space(handle.transaction(), caller, at.space)
            .await?
            .0;
        let matches = match ItemRef::parse(KeyKind::File, at.file) {
            ItemRef::Id(id) => stored_id(id) == Some(row.id),
            ItemRef::Key(number) => number == row.number,
        };
        if space.id != row.space_id || !matches {
            return Err(AgentFileError::NotFound);
        }
    }
    let task_id = encode_task_id(own_task.random_id);
    let task = check_task(
        access,
        caller,
        TaskTarget {
            path_space: at.map(|at| at.space),
            task_id: &task_id,
        }
        .check(TaskAction::CompleteAgentFile),
    )
    .await
    .map_err(|error| match at {
        Some(_) => error.into(),
        None => unknown_file(error.into()),
    })?;
    let (row, _) = repo
        .by_id(
            &caller.tenant_id,
            store,
            matches!(handle, OperationHandle::Write(_)),
        )
        .await?
        .ok_or(AgentFileError::NotFound)?;
    check_scopes(handle.transaction(), caller, &row).await?;
    if let OperationAccess::Read(_) = access {
        preflight_store_hold(handle.transaction(), &row).await?;
    }
    Ok((task, row))
}

async fn preflight_store_hold(
    tx: &DatabaseTransaction,
    row: &file::Model,
) -> Result<(), AgentFileError> {
    let holds = active_space_holds(tx, [(row.tenant_id, row.space_id)]).await?;
    match holds.get(&row.space_id) {
        Some(hold) => Err(hold.refusal().into()),
        None => Ok(()),
    }
}

async fn read_content_row(
    state: &LibraryState,
    caller: &Caller,
    space: &str,
    file: &str,
) -> Result<file::Model, AgentFileError> {
    state
        .run_read(
            caller,
            "get_file_url",
            CallTarget::Space(space),
            async |handle| checked_content(handle, caller, space, file).await,
        )
        .await
}

async fn checked_content(
    handle: OperationHandle<'_>,
    caller: &Caller,
    space: &str,
    file: &str,
) -> Result<file::Model, AgentFileError> {
    let row = completed_file(handle, caller, space, ItemRef::parse(KeyKind::File, file)).await?;
    version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    check_scopes(handle.transaction(), caller, &row).await?;
    Ok(row)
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

fn part_open(row: &file::Model, offset: u64) -> Result<bool, AgentFileError> {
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
    if offset > row.received as u64 {
        return Err(AgentFileError::StoreIncomplete {
            received: row.received as u64,
        });
    }
    Ok(offset == row.received as u64)
}

fn ended_store_error(row: &file::Model, caller: &Caller) -> AgentFileError {
    if caller.agent_id() != Some(row.agent_id) {
        return AgentFileError::StoreEnded;
    }
    match (row.end_code.as_deref(), row.end_detail.clone()) {
        (Some(SECRET_FOUND_CODE), Some(detail)) => AgentFileError::SecretFound { detail },
        (Some(SCAN_UNFINISHED_CODE), Some(detail)) => AgentFileError::ScanUnfinished { detail },
        (Some(code), _) if code == AgentFileError::LargerThanDeclared.code() => {
            AgentFileError::LargerThanDeclared
        }
        _ => AgentFileError::StoreEnded,
    }
}

fn report_ready(row: &file::Model, caller: &Caller, sent: u64) -> Result<(), AgentFileError> {
    if row.refused_at.is_some() {
        return Err(ended_store_error(row, caller));
    }
    if row.completed_at.is_some() {
        return Ok(());
    }
    part_open(row, row.received as u64)?;
    if sent < row.received as u64 {
        return Err(AgentFileError::SentBelowReceived {
            received: row.received as u64,
        });
    }
    if sent > row.received as u64 || sent < stored_declared_size(row)? {
        return Err(AgentFileError::StoreIncomplete {
            received: row.received as u64,
        });
    }
    Ok(())
}

fn counted<'a>(
    body: ByteStream<'a>,
    declared_size: u64,
    offset: u64,
    overrun: Arc<OnceLock<Overrun>>,
) -> ByteStream<'a> {
    let remaining = declared_size.saturating_sub(offset);
    let limit = PART_SIZE_LIMIT.min(remaining);
    let mut received = 0;
    body.map(move |chunk| {
        let chunk = chunk?;
        received += chunk.len() as u64;
        if received > limit {
            let _ = overrun.set(if PART_SIZE_LIMIT < remaining {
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
    let (_, row) = read_store(state, caller, Some(part.at.clone()), part.store).await?;
    if !part_open(&row, part.offset)? {
        return Ok(StoreProgress {
            received: row.received as u64,
        });
    }
    let current = multipart(&row)?;
    let storage_key = stored_key(&row)?;
    let ours = if current.upload_id.is_none() {
        Some(streams.blobs.create_multipart(storage_key).await?)
    } else {
        None
    };
    let claimed = state
        .run_write(async |write| claim_part(write, caller, part, &sealed, ours.as_ref()).await)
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
        Claim::Progress(received) => return Ok(StoreProgress { received }),
        Claim::Upload(upload, number) => (upload, number),
    };
    let receipt = streams
        .blobs
        .put_part(&upload, number, sealed.bytes.clone())
        .await?;
    state
        .run_write(async |write| commit_part(write, caller, part, &sealed, receipt).await)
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
    write
        .begin_operation(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(Some(&part.at), part.store),
        )
        .await??;
    let (_, row) = checked_store(write.access(), caller, Some(&part.at), part.store).await?;
    check_scopes(write.transaction(), caller, &row).await?;
    if !part_open(&row, part.offset)? {
        write.finish_without_record();
        return Ok(StoreProgress {
            received: row.received as u64,
        });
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
        updated.received = Set(row.received + sealed.plain_len as i64);
        updated.multipart = Set(Some(
            serde_json::to_value(state).map_err(anyhow::Error::from)?,
        ));
        AgentFileRepository::builder()
            .connection(write.transaction())
            .build()
            .update(updated)
            .await?;
        write.finish_without_record();
        return Ok(StoreProgress {
            received: row.received as u64 + sealed.plain_len,
        });
    }
    write.finish_without_record();
    Ok(StoreProgress {
        received: row.received as u64,
    })
}

async fn claim_part(
    write: &mut Write<'_>,
    caller: &Caller,
    part: &StorePart<'_>,
    sealed: &SealedPart,
    ours: Option<&Upload>,
) -> Result<(Claim, bool), AgentFileError> {
    write
        .begin_operation(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(Some(&part.at), part.store),
        )
        .await??;
    let (_, row) = checked_store(write.access(), caller, Some(&part.at), part.store).await?;
    check_scopes(write.transaction(), caller, &row).await?;
    write.finish_without_record();
    if !part_open(&row, part.offset)? {
        return Ok((Claim::Progress(row.received as u64), false));
    }
    let mut multipart = multipart(&row)?;
    // Differing ciphertext must never leave the server under the same key and frame nonce.
    if multipart
        .pending
        .as_ref()
        .is_some_and(|p| p.fingerprint != sealed.fingerprint)
    {
        return Ok((Claim::Changed(row.received as u64), false));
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
    AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row)
        .await?;
    Ok((Claim::Upload(upload, number), adopted))
}

async fn end_scan_refusal(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    report: &StoreReport<'_>,
    error: AgentFileError,
) -> Result<bool, AgentFileError> {
    let row = state
        .run_write(async |write| {
            write
                .begin_operation(
                    caller,
                    WriteOperation::RefuseAgentFile,
                    store_target(report.at.as_ref(), report.store),
                )
                .await??;
            let (_, row) =
                checked_store(write.access(), caller, report.at.as_ref(), report.store).await?;
            check_scopes(write.transaction(), caller, &row).await?;
            if row.completed_at.is_some() || row.refused_at.is_some() {
                write.finish_without_record();
                return Ok::<_, AgentFileError>(row);
            }
            end_store(
                write,
                &row,
                &caller.tenant_id,
                (error.code(), Some(error.to_string())),
                WriteOperation::RefuseAgentFile,
            )
            .await?;
            Ok(row)
        })
        .await?;
    if row.completed_at.is_some() {
        return Ok(row.scanned);
    }
    if let Some(storage_key) = row.storage_key.as_deref()
        && let Err(error) = streams.blobs.delete(storage_key).await
    {
        tracing::warn!(%error, "ended store deletion failed");
    }
    Err(if row.refused_at.is_some() {
        ended_store_error(&row, caller)
    } else {
        error
    })
}

async fn end_oversized(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    part: &StorePart<'_>,
) -> Result<StoreProgress, AgentFileError> {
    let row = state
        .run_write(async |write| {
            write
                .begin_operation(
                    caller,
                    WriteOperation::RefuseAgentFile,
                    store_target(Some(&part.at), part.store),
                )
                .await??;
            let (_, row) =
                checked_store(write.access(), caller, Some(&part.at), part.store).await?;
            check_scopes(write.transaction(), caller, &row).await?;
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
        return Ok(StoreProgress {
            received: row.received as u64,
        });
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

async fn finish_object(
    streams: &FileStreams,
    caller: &Caller,
    row: &file::Model,
) -> Result<(), AgentFileError> {
    let state = multipart(row)?;
    let storage_key = stored_key(row)?;
    let declared_size = stored_declared_size(row)?;
    let location = version_location(storage_key)?.ok_or(AgentFileError::NotFound)?;
    let header = ObjectHeader::from_bytes(&state.header)?;
    let result = if declared_size == 0 {
        let key = streams.keys.for_write(&scope_chain(caller, row)?).await?;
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
    row: &file::Model,
    tenant: &str,
    refusal: (&str, Option<String>),
    operation: WriteOperation,
) -> Result<(), AgentFileError> {
    let mut model = row.clone().into_active_model();
    model.refused_at = Set(Some(stored_time(now_millis()?)?));
    model.end_code = Set(Some(refusal.0.to_owned()));
    model.end_detail = Set(refusal.1);
    AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    write.settle_store(row.id, None).await?;
    write.record(operation, tenant, vec![agent_file_refs(row)]);
    Ok(())
}

async fn end_abandoned_store(
    write: &mut Write<'_>,
    now: SystemTime,
) -> Result<bool, AgentFileError> {
    write.begin_server_operation_as(WriteOperation::EndAbandonedStores)?;
    let before = DateTime::<Utc>::from(now).fixed_offset();
    let repo = AgentFileRepository::builder()
        .connection(write.transaction())
        .build();
    let mut after = None;
    let row = loop {
        let Some((id, tenant)) = repo.expired_store(before, after).await? else {
            write.finish_without_record();
            return Ok(false);
        };
        after = Some(id);
        if lock_live_job_tenant(write.transaction(), tenant)
            .await
            .map_err(SpaceAccessError::from)?
            && let Some(row) = repo.try_lock_expired_store(id, before).await?
        {
            break row;
        }
    };
    open_space(write, row.space_id, SpaceEntry::Other).await?;
    end_store(
        write,
        &row,
        &row.tenant_id.to_string(),
        (AgentFileError::StoreEnded.code(), None),
        WriteOperation::EndAbandonedStores,
    )
    .await?;
    Ok(true)
}

#[derive(Clone, Debug)]
struct PreparedText {
    location: Location,
    plain_size: u64,
    hidden_runs: u64,
    lines: Option<u64>,
}

pub(super) async fn schedule_deleted_file_purge(
    tx: &DatabaseTransaction,
    row: &file::Model,
    class: PurgeClass,
    deadline: SystemTime,
) -> Result<(), AgentFileError> {
    if let Some(storage_key) = row.storage_key.as_deref()
        && let Some(location) = version_location(storage_key)?
    {
        // Storage retention APIs take one location at a time; no bulk form exists.
        take_bytes(tx, &location).await?;
        record_bytes(tx, &location, class, deadline).await?;
    }
    if let Some(text_key) = &row.text_storage_key
        && let Some(location) = text_location(text_key)?
    {
        take_bytes(tx, &location).await?;
        record_bytes(tx, &location, class, deadline).await?;
    }
    Ok(())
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

async fn scan_and_prepare_text(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    report: &StoreReport<'_>,
    row: &file::Model,
) -> Result<(bool, Option<PreparedText>), AgentFileError> {
    let location = version_location(stored_key(row)?)?.ok_or(AgentFileError::NotFound)?;
    let key = streams.keys.for_read(&scope_chain(caller, row)?).await?;
    let bytes = collect_stream(
        content_bytes(
            streams,
            &key,
            &location,
            sealed_len(row.received as u64),
            None,
        )
        .await?,
        row.received as usize,
    )
    .await?;
    let file_name = stored_name(row)?.to_owned();
    let outcome = spawn_blocking(move || file_scan::scan_and_extract(&file_name, &bytes))
        .await
        .map_err(anyhow::Error::from)?;
    if let Some(error) = outcome.verdict.refusal(stored_name(row)?) {
        let scanned = end_scan_refusal(state, streams, caller, report, error).await?;
        return Ok((scanned, None));
    }
    let extracted = match outcome.extracted {
        Some(text) => write_texts_object(state, streams, caller, row, text).await?,
        None => None,
    };
    Ok((true, extracted))
}

async fn write_texts_object(
    state: &LibraryState,
    streams: &FileStreams,
    caller: &Caller,
    row: &file::Model,
    extracted: file_scan::ExtractedText,
) -> Result<Option<PreparedText>, AgentFileError> {
    let hidden_runs = extracted.hidden_runs.len() as u64;
    let lines = file_scan::is_own_text(file_scan::classify_file_kind(stored_name(row)?))
        .then(|| file_scan::text_line_count(&extracted.text));
    let (runs_len_be, runs_json) = file_scan::encode_runs_header(&extracted.hidden_runs)?;
    let raw_bytes = extracted.text.into_bytes();
    let plain_size = (file_scan::RUNS_LEN_BYTES as u64)
        .checked_add(runs_json.len() as u64)
        .and_then(|len| len.checked_add(raw_bytes.len() as u64))
        .ok_or(AgentFileError::FileTooLarge)?;
    let location = Location::new(
        &streams.root,
        &Scope {
            kind: ScopeKind::Tenant,
            id: require_stored_id(&caller.tenant_id)?,
        },
        ObjectKind::Texts,
        Uuid::now_v7(),
    )?;
    let expires = SystemTime::now() + STORE_LIFETIME;
    let reserved = state
        .run_write(async |write| {
            reserve_extracted_text(write, caller, row.id, &location, expires).await
        })
        .await?;
    if !reserved {
        return Ok(None);
    }
    let key = streams.keys.for_write(&scope_chain(caller, row)?).await?;
    let plain = stream::iter([
        Ok(runs_len_be.to_vec().into()),
        Ok(runs_json.into()),
        Ok(raw_bytes.into()),
    ])
    .boxed();
    write_blob(
        streams.blobs.clone(),
        location.as_str(),
        seal(&key, &location, plain),
    )
    .await?;
    Ok(Some(PreparedText {
        location,
        plain_size,
        hidden_runs,
        lines,
    }))
}

async fn reserve_extracted_text(
    write: &mut Write<'_>,
    caller: &Caller,
    id: Uuid,
    location: &Location,
    expires: SystemTime,
) -> Result<bool, AgentFileError> {
    write.begin_server_operation_as(WriteOperation::CompleteAgentFile)?;
    lock_tenant_for_write(write.transaction(), &caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let (row, _) = AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .by_id(&caller.tenant_id, &id.to_string(), true)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    open_space(write, row.space_id, SpaceEntry::Other).await?;
    let live = part_open(&row, row.received as u64)?;
    if live {
        record_bytes(write.transaction(), location, PurgeClass::Hour, expires).await?;
    }
    write.finish_without_record();
    Ok(live)
}

fn scanned_text_ref(
    caller: &Caller,
    row: &file::Model,
) -> Result<Option<(Location, u64, ScopeChain)>, AgentFileError> {
    if !row.scanned {
        return Ok(None);
    }
    let key = row
        .text_storage_key
        .as_deref()
        .ok_or(StorageError::Corrupt)?;
    let location = text_location(key)?.ok_or(StorageError::Corrupt)?;
    let size = u64::try_from(row.text_size.ok_or(StorageError::Corrupt)?)
        .map_err(|_| StorageError::Corrupt)?;
    Ok(Some((location, size, scope_chain(caller, row)?)))
}

async fn read_texts_object(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    plain_size: u64,
) -> Result<file_scan::RenderedAgentText, AgentFileError> {
    if plain_size <= INLINE_STORE_LIMIT {
        read_texts_inline(streams, key, location, plain_size).await
    } else {
        read_texts_ranged(streams, key, location, plain_size).await
    }
}

async fn read_texts_inline(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    plain_size: u64,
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
    file_scan::render_agent_text(raw_text, &runs)
}

async fn read_texts_ranged(
    streams: &FileStreams,
    key: &ScopeKey,
    location: &Location,
    plain_size: u64,
) -> Result<file_scan::RenderedAgentText, AgentFileError> {
    let sealed = sealed_len(plain_size);
    let first_end = (FRAME_LEN as u64).min(plain_size);
    let first = collect_stream(
        content_bytes(streams, key, location, sealed, Some(0..first_end)).await?,
        first_end as usize,
    )
    .await?;
    let runs_len = file_scan::parse_runs_len(&first)?;
    let text_offset = (file_scan::RUNS_LEN_BYTES as u64)
        .checked_add(runs_len)
        .ok_or(StorageError::Corrupt)?;
    if text_offset > plain_size {
        return Err(StorageError::Corrupt.into());
    }
    let runs_bytes = read_runs_bytes(streams, (key, location, sealed), &first, text_offset).await?;
    let runs = file_scan::parse_runs_json(&runs_bytes)?;
    let raw_len = plain_size - text_offset;
    let merged = file_scan::merged_hidden_spans(&runs, raw_len)?;
    let plan = file_scan::visible_read_plan(&merged, raw_len, FRAME_LEN as u64);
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
    )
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

fn stored_key(row: &file::Model) -> Result<&str, AgentFileError> {
    row.storage_key.as_deref().ok_or(AgentFileError::NotFound)
}

fn stored_name(row: &file::Model) -> Result<&str, AgentFileError> {
    row.file_name.as_deref().ok_or(AgentFileError::NotFound)
}

fn stored_declared_size(row: &file::Model) -> Result<u64, AgentFileError> {
    row.declared_size
        .map(|size| size as u64)
        .ok_or(AgentFileError::NotFound)
}

fn stored_expires_at(row: &file::Model) -> Result<i64, AgentFileError> {
    row.expires_at
        .map(wire_time)
        .ok_or(AgentFileError::NotFound)
}

async fn collect_stream(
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
