use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::ops::Range;
use std::slice::from_ref;
use std::str;
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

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
    lock_scope_for_publish, open, open_range, queue_erased_bytes, record_bytes, record_bytes_many,
    seal, seal_part, sealed_len, take_bytes, write as write_blob,
};
use lorebay_types::{Clock, Secret, Sha256, TextHiddenRun};
use sea_orm::sea_query::{Alias, Expr, LockType, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, IntoActiveModel, Set};
use serde::de::Error as DeserializeError;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use thiserror::Error;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, sleep};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::agent_files::{
    AttachmentParent, AttachmentRegistration, agent_file_refs, check_attachment_access, completed,
    insert_attachment_registration, insert_registration, path_file, record_file_work, replayed,
    version_record_id,
};
use super::agent_files::{SCAN_UNFINISHED_CODE, SECRET_FOUND_CODE};
use super::file_gone::{
    FILE_GONE_REMOVED, erased_values, erased_values_with_by, gone_code, gone_line, pick_tombstone,
};
use super::file_scan::{self, FileReader, PlainTextBuffer, RefusalFile};
use super::id::encode_task_id;
use super::key::{ItemRef, KeyKind, format_key};
use super::knowledge_file_calls::{
    call_operation, end_knowledge_call_stores, is_staged, lock_call_rows,
};
use super::knowledge_files::{KnowledgeUpload, complete_knowledge_file, replay_knowledge_upload};
use super::people::people_names;
use super::pins::purge_file_version_pins;
use super::previews::queue_rendition_bytes;
use super::previews::{pending_job, rendition_name};
use super::request_decide::database_now;
use super::space_access::{
    AuthorizedSpace, READ_ROLES, SpaceAccessError, SpaceRole, WRITE_ROLES, check_space,
    check_space_membership, local_viewer_refusal, tenant_space,
};
use super::space_files::{
    ErasedFileVersion, FileDetailBody, file_detail_with_capture, space_file_at,
};
use super::space_state::{SpaceEntry, open_locked_space, open_space};
use super::storage_events::{PurgeEvents, StorageSettlement, ended_store_refs};
use super::stored::{require_stored_id, stored_id, stored_time, wire_time};
use super::task_access::{TaskAccessError, TaskAction, check_file_report, check_task};
use super::tenants::lock_live_job_tenant;
use super::time::now_millis;
use super::turned_down::TurnedDown;
use super::upload_address::upload_key;
use crate::entity::{
    space, space_agent_file as file, space_agent_file_version as version, space_goal,
    space_goal_finding, space_task,
};
use crate::operation::OperationAccess;
use crate::repository::{
    AgentFileReportRepository, AgentFileRepository, AgentFileVersionRepository,
    DeliverableTombstone, GoalCheckRepository, GoalFindingRepository, GoalRepository,
    MemberRepository, PersonRepository, RESULT_BATCH, RenderJobRepository, SpaceRepository,
    TaskRepository, TaskResultDeliverableRepository, TenantRepository, active_space_holds,
};
use crate::{
    ActorChannel, AgentFileCompleted, AgentFileError, CallTarget, Caller, CallerError,
    Entitlements, EventLog, FileStreams, FileVersionState, GoalError, KnowledgeError, LibraryState,
    NewAgentFile, OperationHandle, PART_MIN_SIZE, PersonSignInLookup, StorageOrigin, TargetKind,
    TaskTarget, TenantError, UPLOADS_SURFACE, Write, WriteOperation, lock_tenant_for_write,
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
    pub task_id: Option<Secret<String>>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub goal_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check_id: Option<String>,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub knowledge_id: Option<String>,
    pub upload: String,
    pub state: &'static str,
    pub declared_size: u64,
    pub received: u64,
    pub expires_at: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_title: Option<String>,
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
    Finding(Box<crate::RecordedFinding>),
    Knowledge(Box<KnowledgeUpload>),
    Open(AgentFileStore),
    Staged(AgentFileStore),
}

/// What committing a report answers: a task file or a check finding.
#[derive(Clone, Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "RecordedFinding carries the check and findings inline"
)]
pub enum CompletedUpload {
    Finding(Box<crate::RecordedFinding>),
    Knowledge(Box<KnowledgeUpload>),
    Staged(AgentFileStore),
    Task(AgentFileCompleted),
}

#[derive(Debug, Error)]
pub enum CompleteUploadError {
    #[error(transparent)]
    Database(#[from] DbErr),
    #[error(transparent)]
    File(#[from] AgentFileError),
    #[error(transparent)]
    Goal(#[from] GoalError),
    #[error(transparent)]
    Internal(#[from] anyhow::Error),
    #[error(transparent)]
    Knowledge(#[from] KnowledgeError),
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
    if input.file.capture {
        caller.agent()?;
    }
    let person_sign_in = if caller.is_agent() {
        caller.agent()?;
        None
    } else {
        Some(person_store_sign_in(caller)?)
    };
    let id = Uuid::now_v7();
    write.check_store(caller, id, input.size).await??;
    let location = store_version_location(streams, caller)?;
    let expires = SystemTime::now() + write.state().settings().core.files.unfinished_upload;
    let store = version::ActiveModel {
        id: Set(id),
        person_sign_in_id: Set(person_sign_in),
        storage_key: Set(Some(location.as_str().to_owned())),
        declared_size: Set(Some(input.size as i64)),
        received: Set(Some(0)),
        expires_at: Set(Some(DateTime::<Utc>::from(expires).fixed_offset())),
        multipart: Set(Some(
            serde_json::to_value(Multipart::new()?).map_err(anyhow::Error::from)?,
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

fn store_version_location(
    streams: &FileStreams,
    caller: &Caller,
) -> Result<Location, AgentFileError> {
    Ok(Location::new(
        &streams.root,
        &Scope {
            kind: ScopeKind::Tenant,
            id: require_stored_id(&caller.tenant_id)?,
        },
        ObjectKind::Versions,
        Uuid::now_v7(),
    )?)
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
                let row = authorized_started_store(handle, caller, file_id).await?;
                lorebay_http::record_write_target_for(
                    WriteOperation::CompleteAgentFile.as_str(),
                    Some(row.file_id),
                );
                let parent =
                    file_parent(handle.transaction(), (row.tenant_id, row.file_id), None).await?;
                if !is_scrubbed_removed_goal_file(&parent, &row) {
                    check_store_owner(caller, &row)?;
                    check_scopes(handle.transaction(), &row).await?;
                }
                if parent.goal_id.is_some() {
                    return read_started_goal_file(state, handle, caller, (parent, row)).await;
                }
                if parent.knowledge_id.is_some() {
                    return read_started_knowledge_file(state, handle, caller, (parent, row)).await;
                }
                let task_id = row.task_id.ok_or(AgentFileError::NotFound)?;
                let task = TaskRepository::builder()
                    .connection(handle.transaction())
                    .build()
                    .by_id(&task_id.to_string())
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

fn is_scrubbed_removed_goal_file(parent: &file::Model, row: &version::Model) -> bool {
    parent.goal_id.is_some()
        && row.version_number.is_some()
        && row.erased_at.is_some()
        && row.person_id.is_none()
        && row.person_sign_in_id.is_none()
        && row.agent_id.is_none()
}

async fn authorized_started_store(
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
    Ok(row)
}

/// The size `store` declared, for a report that brings no count of its own.
pub async fn read_agent_file_store_size(
    state: &LibraryState,
    caller: &Caller,
    store: &str,
) -> Result<u64, AgentFileError> {
    let (_, _, row) = read_store(state, caller, None, store).await?;
    lorebay_http::record_write_target_for(
        WriteOperation::CompleteAgentFile.as_str(),
        Some(row.file_id),
    );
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
    let (parent, row) = check_report_with_refusals(state, caller, &report).await?;
    lorebay_http::record_write_target_for(
        WriteOperation::CompleteAgentFile.as_str(),
        Some(row.file_id),
    );
    report_ready(&row, caller, &state.settings().catalogs, report.sent)?;
    if row.completed_at.is_some() || is_staged(&row) {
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

async fn check_report_with_refusals(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
) -> Result<(file::Model, version::Model), AgentFileError> {
    let ended = match read_report_store(state, caller, report).await {
        Ok(pair) => return Ok(pair),
        Err(error @ AgentFileError::GoalRefused { .. }) => {
            refuse_goal_report_store(state, caller, report, error).await?
        }
        Err(AgentFileError::Access(TaskAccessError::Space(refusal)))
            if terminal_knowledge_access(&refusal) =>
        {
            settle_knowledge_report_access_refusal(state, caller, report, &refusal).await?
        }
        Err(error) => return Err(error),
    };
    if let Some(ended) = ended {
        return Err(ended);
    }
    read_report_store(state, caller, report).await
}

fn terminal_knowledge_access(error: &SpaceAccessError) -> bool {
    matches!(
        error,
        SpaceAccessError::ViewerOnly { .. }
            | SpaceAccessError::PermissionRequired
            | SpaceAccessError::Archived { .. }
            | SpaceAccessError::Held { .. }
    )
}

/// Ends a person's unfinished Knowledge store when the report's refusal still holds under lock.
pub async fn settle_knowledge_report_access_refusal(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
    refusal: &SpaceAccessError,
) -> Result<Option<AgentFileError>, AgentFileError> {
    if !terminal_knowledge_access(refusal) {
        return Ok(None);
    }
    state
        .run_retrying_write(async |write| {
            settle_knowledge_report_refusal(write, caller, report).await
        })
        .await
}

async fn settle_knowledge_report_refusal(
    write: &mut Write<'_>,
    caller: &Caller,
    report: &StoreReport<'_>,
) -> Result<Option<AgentFileError>, AgentFileError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RefuseAgentFile,
            store_target(report.at.as_ref(), report.store),
        )
        .await??;
    let tx = write.transaction();
    let candidate = store_row(tx, caller, report.store).await?;
    if candidate.knowledge_id.is_none() || !owns_person_store(caller, &candidate) {
        write.finish_without_record();
        return Ok(None);
    }
    lock_call_rows(tx, &candidate).await?;
    let parent = file_parent(tx, (candidate.tenant_id, candidate.file_id), None).await?;
    if let Some(at) = &report.at {
        check_store_path(tx, caller, at, &parent).await?;
    }
    let space = candidate.space_id.to_string();
    let allowed = async {
        let access = authorize_removal_member(write, caller, &space).await?;
        open_space(write, access.space.id, SpaceEntry::Target(access.role)).await?;
        Ok::<_, AgentFileError>(())
    }
    .await;
    let Err(error) = allowed else {
        write.finish_without_record();
        return Ok(None);
    };
    if !matches!(&error, AgentFileError::Access(TaskAccessError::Space(refusal)) if terminal_knowledge_access(refusal))
    {
        return Err(error);
    }
    let (_, row) = lock_store(write.handle(), parent, candidate, false).await?;
    check_store_owner(caller, &row)?;
    finish_refused_knowledge_report(write, caller, &row, &error).await?;
    Ok(Some(error))
}

async fn finish_refused_knowledge_report(
    write: &mut Write<'_>,
    caller: &Caller,
    row: &version::Model,
    error: &AgentFileError,
) -> Result<(), AgentFileError> {
    check_scopes(write.transaction(), row).await?;
    if row.completed_at.is_some() || row.refused_at.is_some() {
        write.finish_without_record();
        return Ok(());
    }
    queue_version_bytes_for_deletion(
        write.transaction(),
        from_ref(row),
        PurgeClass::Hour,
        SystemTime::now(),
    )
    .await?;
    let detail = json!({ "detail": error.message().english() });
    end_store(
        write,
        row,
        &caller.tenant_id,
        (error.code(), Some(detail)),
        WriteOperation::RefuseAgentFile,
    )
    .await?;
    Ok(())
}

async fn refuse_goal_report_store(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
    _refusal: AgentFileError,
) -> Result<Option<AgentFileError>, AgentFileError> {
    let ids = state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(report.at.as_ref(), report.store),
            async |handle| {
                let row = store_row(handle.transaction(), caller, report.store).await?;
                Ok::<_, AgentFileError>(row.goal_id.map(|goal_id| (goal_id, row.file_id, row.id)))
            },
        )
        .await?;
    let Some(ids) = ids else {
        return Ok(None);
    };
    let outcome = state
        .run_retrying_write(async |write| {
            super::goals::refuse_goal_store_if_pending(write, caller, ids).await
        })
        .await
        .map_err(goal_preflight_error)?;
    Ok(outcome.map(goal_preflight_error))
}

/// Publishes a prepared report inside an existing write transaction, returning the outcome for a task file or check finding.
///
/// For a check file, a terminal goal refusal ends the store in the same write and returns `Ok(Err(refusal))`
/// so the caller can commit the ended store before answering the refusal error.
pub async fn complete_upload_in_write(
    write: &mut Write<'_>,
    caller: &Caller,
    prepared: PreparedReport<'_>,
) -> Result<Result<CompletedUpload, CompleteUploadError>, CompleteUploadError> {
    let row = store_row(write.transaction(), caller, prepared.report.store).await?;
    if let Some(goal_id) = row.goal_id {
        let PreparedReport {
            reported_at,
            content,
            ..
        } = prepared;
        let outcome = super::goals::complete_goal_file(
            write,
            caller,
            (goal_id, row.file_id, row.id),
            (reported_at, content),
        )
        .await?;
        return match outcome {
            super::goals::GoalFileCommit::Committed(finding) => {
                Ok(Ok(CompletedUpload::Finding(finding)))
            }
            super::goals::GoalFileCommit::Refused(error) => Ok(Err(error.into())),
        };
    }
    if row.knowledge_id.is_some() {
        let input = (
            prepared.reported_at,
            prepared.content,
            prepared.attempt_id.map(ExtractFence::Attempt),
        );
        return complete_knowledge_file(write, caller, row, input).await;
    }
    let file = complete_agent_file(write, caller, prepared).await?;
    Ok(Ok(CompletedUpload::Task(file)))
}

/// Finishes a prepared report for either a task file or a check attachment.
pub async fn complete_upload(
    state: &LibraryState,
    caller: &Caller,
    prepared: PreparedReport<'_>,
) -> Result<CompletedUpload, CompleteUploadError> {
    state
        .run_retrying_write(async |write| complete_upload_in_write(write, caller, prepared).await)
        .await?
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
    (goal_id, knowledge_id): (Option<Uuid>, Option<Uuid>),
) -> Result<(), AgentFileError> {
    if caller.is_agent() {
        state
            .run_retrying_write(async |write| {
                complete_agent_file(write, caller, prepared.clone()).await
            })
            .await?;
        return Ok(());
    }
    let fence = prepared.attempt_id.map(ExtractFence::Attempt);
    let target_store = prepared.report.store.to_owned();
    if knowledge_id.is_some() {
        let row = state
            .run_read(
                caller,
                WriteOperation::CompleteAgentFile,
                store_target(prepared.report.at.as_ref(), &target_store),
                async |handle| store_row(handle.transaction(), caller, &target_store).await,
            )
            .await?;
        let outcome = run_fenced_person_write(
            state,
            caller,
            call_operation(&row),
            store_target(prepared.report.at.as_ref(), &target_store),
            &FencedPersonStep::Knowledge(prepared.clone(), fence),
        )
        .await?;
        return match outcome {
            FencedPersonOutcome::GoalRefused(error) => Err(error),
            _ => Ok(()),
        };
    }
    if let Some(goal_id) = goal_id {
        return complete_fenced_person_goal_extract(state, caller, prepared, (goal_id, fence))
            .await;
    }
    complete_fenced_person_extract(state, caller, prepared, (&target_store, fence)).await
}

enum FencedPersonStep<'a> {
    Goal(Uuid, PreparedReport<'a>, Option<ExtractFence>),
    Knowledge(PreparedReport<'a>, Option<ExtractFence>),
    Refusal(
        &'a StoreReport<'a>,
        (&'a str, Option<Value>),
        Option<ExtractFence>,
    ),
    Task(PreparedReport<'a>, Option<ExtractFence>),
}

enum FencedPersonOutcome {
    Done,
    GoalRefused(AgentFileError),
    Refused(Box<(version::Model, bool)>),
}

async fn run_fenced_person_write(
    state: &LibraryState,
    caller: &Caller,
    operation: WriteOperation,
    target: CallTarget<'_>,
    step: &FencedPersonStep<'_>,
) -> Result<FencedPersonOutcome, AgentFileError> {
    let reruns = state.settings().core.write_tries;
    crate::retry_stale_plan(
        reruns,
        || async {
            let mut current = caller.clone();
            for attempt in 0..=reruns {
                let outcome = state
                    .run_write(async |write| {
                        let live = match begin_fenced_person_settlement(
                            write, &current, operation, target,
                        )
                        .await?
                        {
                            Ok(live) => live,
                            Err(refreshed) => {
                                return Err(FencedStep::RefreshCaller(Box::new(refreshed)));
                            }
                        };
                        run_fenced_step(write, &live, step)
                            .await
                            .map_err(FencedStep::Failed)
                    })
                    .await;
                match outcome {
                    Ok(completed) => return Ok(completed),
                    Err(FencedStep::RefreshCaller(refreshed)) if attempt < reruns => {
                        current = *refreshed;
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

async fn run_fenced_step(
    write: &mut Write<'_>,
    live: &Caller,
    step: &FencedPersonStep<'_>,
) -> Result<FencedPersonOutcome, AgentFileError> {
    match step {
        FencedPersonStep::Task(prepared, fence) => {
            complete_agent_file_body(write, live, prepared.clone(), *fence).await?;
            Ok(FencedPersonOutcome::Done)
        }
        FencedPersonStep::Goal(goal_id, prepared, fence) => {
            let store_id = stored_id(prepared.report.store).ok_or(AgentFileError::NotFound)?;
            let row = store_row(write.transaction(), live, prepared.report.store).await?;
            let outcome = super::goals::complete_goal_file_fenced(
                write,
                live,
                (*goal_id, row.file_id, store_id),
                (prepared.reported_at, prepared.content.clone(), *fence),
            )
            .await
            .map_err(goal_preflight_error)?;
            Ok(match outcome {
                super::goals::GoalFileCommit::Committed(_) => FencedPersonOutcome::Done,
                super::goals::GoalFileCommit::Refused(error) => {
                    FencedPersonOutcome::GoalRefused(goal_preflight_error(error))
                }
            })
        }
        FencedPersonStep::Knowledge(prepared, fence) => {
            let row = store_row(write.transaction(), live, prepared.report.store).await?;
            let input = (prepared.reported_at, prepared.content.clone(), *fence);
            let result = complete_knowledge_file(write, live, row, input)
                .await
                .map_err(super::knowledge_files::upload_file_error)?;
            Ok(match result {
                Ok(_) => FencedPersonOutcome::Done,
                Err(error) => FencedPersonOutcome::GoalRefused(
                    super::knowledge_files::upload_file_error(error),
                ),
            })
        }
        FencedPersonStep::Refusal(report, refusal, fence) => {
            let outcome =
                end_scan_refusal_body(write, live, report, (refusal.0, refusal.1.clone()), *fence)
                    .await?;
            Ok(FencedPersonOutcome::Refused(Box::new(outcome)))
        }
    }
}

async fn complete_fenced_person_extract(
    state: &LibraryState,
    caller: &Caller,
    prepared: PreparedReport<'_>,
    (target_store, fence): (&str, Option<ExtractFence>),
) -> Result<(), AgentFileError> {
    run_fenced_person_write(
        state,
        caller,
        WriteOperation::CompleteAgentFile,
        store_target(None, target_store),
        &FencedPersonStep::Task(prepared, fence),
    )
    .await?;
    Ok(())
}

async fn complete_fenced_person_goal_extract(
    state: &LibraryState,
    caller: &Caller,
    prepared: PreparedReport<'_>,
    (goal_id, fence): (Uuid, Option<ExtractFence>),
) -> Result<(), AgentFileError> {
    let goal_str = goal_id.to_string();
    match run_fenced_person_write(
        state,
        caller,
        WriteOperation::AddFinding,
        CallTarget::Object(TargetKind::Goal, &goal_str),
        &FencedPersonStep::Goal(goal_id, prepared, fence),
    )
    .await?
    {
        FencedPersonOutcome::GoalRefused(error) => Err(error),
        FencedPersonOutcome::Done | FencedPersonOutcome::Refused(_) => Ok(()),
    }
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
    lorebay_http::record_write_target_for(
        WriteOperation::CompleteAgentFile.as_str(),
        Some(row.file_id),
    );
    let task = task.ok_or(AgentFileError::NotFound)?;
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

enum FencedStep {
    Failed(AgentFileError),
    RefreshCaller(Box<Caller>),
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
    state
        .settings()
        .preview_kinds
        .contains(&PreviewKind::Office)
        && matches!(
            file_scan::classify_file_kind(name),
            "document" | "slides" | "spreadsheet"
        )
}

async fn check_open_report_store(
    (state, handle): (&LibraryState, OperationHandle<'_>),
    caller: &Caller,
    (task, parent, row): (Option<&space_task::Model>, &file::Model, &version::Model),
) -> Result<(), AgentFileError> {
    if let Some(task) = task {
        check_file_report((state, handle), task, caller).await?;
        check_report_name(parent, row)?;
    } else if parent.goal_id.is_some() {
        super::goals::preflight_goal_file_report((state, handle), caller, parent, row)
            .await
            .map_err(goal_preflight_error)?;
    }
    Ok(())
}

async fn prepare_office_extract_report<'a>(
    state: &LibraryState,
    caller: &Caller,
    report: StoreReport<'a>,
    reported_at: i64,
) -> Result<PreparedReport<'a>, AgentFileError> {
    match try_prepare_office_extract_report(state, caller, &report).await {
        Ok(()) => Ok(PreparedReport {
            report,
            reported_at,
            content: None,
            attempt_id: None,
        }),
        Err(AgentFileError::GoalRefused { code, detail }) => {
            let err = AgentFileError::GoalRefused { code, detail };
            if let Some(ended) = refuse_goal_report_store(state, caller, &report, err).await? {
                return Err(ended);
            }
            let (_, row) = read_report_store(state, caller, &report).await?;
            report_ready(&row, caller, &state.settings().catalogs, report.sent)?;
            if row.completed_at.is_some() || is_staged(&row) {
                Ok(PreparedReport {
                    report,
                    reported_at,
                    content: None,
                    attempt_id: None,
                })
            } else {
                Err(AgentFileError::InProgress)
            }
        }
        Err(error) => Err(error),
    }
}

async fn try_prepare_office_extract_report(
    state: &LibraryState,
    caller: &Caller,
    report: &StoreReport<'_>,
) -> Result<(), AgentFileError> {
    if insert_extract_job(state, caller, report).await? {
        wait_for_office_extract(state, caller, report).await?;
    }
    Ok(())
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
            if row.completed_at.is_some() || is_staged(&row) {
                write.finish_without_record();
                return Ok::<_, AgentFileError>(false);
            }
            check_open_report_store(
                (write.state(), write.handle()),
                caller,
                (task.as_ref(), &parent, &row),
            )
            .await?;
            let kind = file_scan::classify_file_kind(stored_name(&parent)?);
            let now = database_now(write.transaction()).await?;
            let mut job = pending_job(
                &row,
                version_record_id(&row)?,
                now,
                (kind, rendition_name(RenditionKind::Extract)),
            );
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
    let poll = state.settings().core.paces.office_report_poll;
    loop {
        match poll_office_extract_once(state, caller, report).await? {
            OfficePoll::Committed => return Ok(()),
            OfficePoll::JobMissing => return Err(AgentFileError::InProgress),
            OfficePoll::Pending => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return Err(AgentFileError::InProgress);
                }
                sleep(poll.min(remaining)).await;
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
                let (task, parent, row) = checked_store(
                    OperationAccess::TaskRead(state, handle),
                    caller,
                    report.at.as_ref(),
                    report.store,
                    StoreCheck::Report,
                )
                .await?;
                report_ready(&row, caller, &state.settings().catalogs, report.sent)?;
                if row.completed_at.is_some() || is_staged(&row) {
                    return Ok::<_, AgentFileError>(OfficePoll::Committed);
                }
                check_open_report_store((state, handle), caller, (task.as_ref(), &parent, &row))
                    .await?;
                let has_job = is_store_scanning(handle.transaction(), row.id).await?;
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

async fn is_store_scanning(tx: &DatabaseTransaction, version_id: Uuid) -> Result<bool, DbErr> {
    Ok(RenderJobRepository::builder()
        .connection(tx)
        .build()
        .for_version(version_id)
        .await?
        .into_iter()
        .any(|job| job.rendition_kind == rendition_name(RenditionKind::Extract)))
}

fn resolver_error(error: anyhow::Error) -> AgentFileError {
    let error = match error.downcast::<CallerError>() {
        Ok(caller) => return AgentFileError::Caller(caller),
        Err(error) => error,
    };
    match error.downcast::<TenantError>() {
        Ok(tenant) => AgentFileError::Tenant(tenant),
        Err(error) => AgentFileError::Internal(error),
    }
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
        .await
        .map_err(resolver_error)?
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
        .await
        .map_err(resolver_error)?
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

pub(in crate::domain) async fn check_extract_fence(
    write: &Write<'_>,
    version_id: Uuid,
    fence: ExtractFence,
) -> Result<bool, AgentFileError> {
    let tx = write.transaction();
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
                && locked.attempts >= write.state().settings().core.preview_tries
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
        && !check_extract_fence(write, row.id, fence).await?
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

pub(super) fn record_file_uploaded(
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
        row.text_visibility_verified = Set(extracted.visibility_verified.then_some(true));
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
    supersede_kept_version(&versions, &parent).await?;
    let row = versions.update(row).await?;
    RenderJobRepository::builder()
        .connection(transaction)
        .build()
        .delete_extract_for_version(row.tenant_id, row.id)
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

async fn supersede_kept_version(
    versions: &AgentFileVersionRepository<'_, DatabaseTransaction>,
    parent: &file::Model,
) -> Result<(), DbErr> {
    let scope = (parent.tenant_id, parent.id);
    if parent.latest_version.is_some()
        && let Some((_, previous)) = versions.latest_live_version(scope).await?
    {
        versions.supersede_latest(scope, previous).await?;
    }
    Ok(())
}

pub(super) fn next_file_version(parent: &file::Model) -> Result<i64, AgentFileError> {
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
) -> Vec<Arc<dyn PurgeFunction>> {
    let mut functions: Vec<Arc<dyn PurgeFunction>> = [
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
                entitlements: entitlements.clone(),
                events: events.clone(),
            }) as Arc<dyn PurgeFunction>
        })
    })
    .collect();
    functions.push(Arc::new(FileVersionRemovalPurge {
        entitlements: entitlements.clone(),
    }));
    functions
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

/// Reads a completed file version with its extracted text and hidden-run count (never for an SVG), or metadata and download address otherwise.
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
        let mut is_link_capture = false;
        if let FileDetailBody::Live(detail) = &mut detail {
            if let Some(capture) = detail
                .file
                .file
                .link
                .as_mut()
                .and_then(|link| link.capture.as_mut())
            {
                capture.text = Some(rendered.text);
                capture.text_cut = rendered.text_cut.clone();
                is_link_capture = true;
            } else {
                detail.file.file.text = Some(rendered.text);
            }
        }
        return Ok(AgentFileRead {
            detail,
            hidden_runs: (!is_link_capture).then_some(rendered.hidden_runs),
            text_cut: if is_link_capture {
                None
            } else {
                rendered.text_cut
            },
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
    let (detail, capture_row) =
        file_detail_with_capture(state, tx, caller, parent.clone(), row.as_ref()).await?;
    let text_ref = if let Some(capture) = detail
        .file
        .file
        .link
        .as_ref()
        .and_then(|link| link.capture.as_ref())
    {
        capture_row
            .as_ref()
            .filter(|_| capture.kind != "svg")
            .map(scanned_text_ref)
            .transpose()?
            .flatten()
    } else {
        let kind = parent
            .file_name
            .as_deref()
            .map(file_scan::classify_file_kind);
        // An SVG's extract is empty, so a read keeps the text its author gave.
        row.as_ref()
            .filter(|_| kind != Some("svg"))
            .map(scanned_text_ref)
            .transpose()?
            .flatten()
    };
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
    let current = if selected.is_none() {
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .latest_live_version((parent.tenant_id, parent.id))
            .await?
            .map(|(_, number)| number)
    } else {
        None
    };
    let number = selected
        .or(current)
        .or(parent.latest_version)
        .filter(|number| *number > 0)
        .ok_or(AgentFileError::NotFound)?;
    Ok(Some(
        AgentFileVersionRepository::builder()
            .connection(tx)
            .build()
            .in_tenant_by_file_and_number((parent.tenant_id, parent.id), number)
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
    let Some((tombstone_code, erased_at)) = version_erasure(tx, row).await? else {
        return Ok(None);
    };
    let by = load_remover_name(tx, row.tenant_id, row.deleted_by.or(row.removed_by)).await?;
    let mut tombstone_values = erased_values_with_by(Some(number), erased_at, by.as_deref());
    if let Some(reason) = &row.delete_reason {
        tombstone_values.insert("reason".into(), Value::String(reason.clone()));
    }
    Ok(Some(ErasedFileVersion {
        number,
        tombstone: gone_line(&tombstone_code, &tombstone_values).english(),
        tombstone_code,
        tombstone_values,
    }))
}

async fn load_remover_name<C: ConnectionTrait>(
    db: &C,
    tenant: Uuid,
    actor: Option<Uuid>,
) -> Result<Option<String>, DbErr> {
    let Some(id) = actor else {
        return Ok(None);
    };
    let key = id.to_string();
    Ok(people_names(db, &tenant.to_string(), from_ref(&key))
        .await?
        .remove(&key))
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
                let file = space_file_at(handle, caller, at).await?;
                Ok((file.space_id.to_string(), file.id.to_string()))
            },
        )
        .await
}

/// Binds a report to a readable file or to the caller's own staged Knowledge file.
pub async fn resolve_upload_report_target(
    state: &LibraryState,
    caller: &Caller,
    at: FileAt<'_>,
    store: &str,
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
                .await;
                match file {
                    Ok(file) => return Ok((file.space_id.to_string(), file.id.to_string())),
                    Err(AgentFileError::NotFound) if !caller.is_agent() => (),
                    Err(error) => return Err(error),
                }
                // A new Knowledge store may have no readable file until the first report lands.
                let row = store_row(handle.transaction(), caller, store).await?;
                if row.knowledge_id.is_none() {
                    return Err(AgentFileError::NotFound);
                }
                check_store_owner(caller, &row)?;
                let parent =
                    file_parent(handle.transaction(), (row.tenant_id, row.file_id), None).await?;
                check_store_path(handle.transaction(), caller, &at, &parent).await?;
                Ok((row.space_id.to_string(), row.file_id.to_string()))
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
    let scanning = is_store_scanning(handle.transaction(), id).await?;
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
        task_id: Some(task_id.into()),
        goal_id: None,
        check_id: None,
        knowledge_id: None,
        upload: format!("{address}?store={id}{key}"),
        state: store_state,
        declared_size: stored_declared_size(row)?,
        received: received(row)?,
        expires_at: stored_expires_at(row)?,
        task_title: Some(task_title),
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
            let step_rows = request.step_rows.min(request.row_ceiling() * 3 / 4);
            let mut keys =
                ranged_file_keys(tx, request.scope, request.from, request.to, step_rows + 1)
                    .await?;
            let more = keys.len() as u64 > step_rows;
            keys.truncate(step_rows as usize);
            let rule = FilePurgeRule {
                cause: self.cause,
                deliverable_step_rows: request.row_ceiling() - step_rows,
            };
            let origins = purge_origins(tx, request.scope, self.cause, &keys).await?;
            let versions = keys
                .iter()
                .take_while(|key| matches!(key.cursor, FileCursor::Version(_)))
                .count();
            if versions > 0
                && request.scope.kind == ScopeKind::Version
                && self.cause != ErasureCause::Removal
                && !purge_file_version_pins(tx, request.scope.id, request.step_rows).await?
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

async fn lock_purge_versions(
    tx: &DatabaseTransaction,
    versions: &AgentFileVersionRepository<'_, DatabaseTransaction>,
    request: &PurgeRequest<'_>,
    keys: &[PurgeKey],
) -> Result<(Vec<file::Model>, Vec<version::Model>), StorageError> {
    let target_ids: BTreeSet<Uuid> = keys
        .iter()
        .filter_map(|key| match key.cursor {
            FileCursor::Version(id) => Some(id),
            FileCursor::File(_) => None,
        })
        .collect();
    let mut lock_ids: Vec<Uuid> = target_ids.iter().copied().collect();
    let parent_ids: BTreeSet<_> = keys.iter().map(|key| key.file).collect();
    let files = AgentFileRepository::builder().connection(tx).build();
    let parents = files
        .lock_by_ids_asc(&parent_ids.iter().copied().collect::<Vec<_>>())
        .await
        .map_err(storage_db)?;
    if request.scope.kind == ScopeKind::Version
        && let Some(parent) = parents.first()
        && let Some((next_id, _)) = versions
            .latest_live_version_excluding((parent.tenant_id, parent.id), &lock_ids)
            .await
            .map_err(storage_db)?
    {
        lock_ids.push(next_id);
    }
    let rows = versions
        .lock_ids(lock_ids)
        .await
        .map_err(storage_db)?
        .into_iter()
        .filter(|row| target_ids.contains(&row.id))
        .collect();
    Ok((parents, rows))
}

async fn purge_versions(
    tx: &DatabaseTransaction,
    request: &PurgeRequest<'_>,
    keys: &[PurgeKey],
    rule: FilePurgeRule,
    settlement: &StorageSettlement<'_>,
) -> Result<usize, StorageError> {
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let (parents, rows) = lock_purge_versions(tx, &versions, request, keys).await?;
    check_version_owners(keys, &parents, &rows)?;
    let now = purge_time(tx).await?;
    let mut erased_at = now;
    if request.scope.kind == ScopeKind::Version
        && let (Some(row), Some(parent)) = (rows.first(), parents.into_iter().next())
        && row.completed_at.is_some()
        && row.erased_at.is_none()
    {
        let Some(at) =
            prepare_version_scrub(tx, (parent, row), (rule, *request.scope), now).await?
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
    let file_scope = rows.first().map(|row| (row.tenant_id, row.file_id));
    finish_version_purge(&versions, rows, erased_at, rule.cause).await?;
    if let Some(scope) = file_scope {
        refresh_current_version(tx, scope)
            .await
            .map_err(storage_db)?;
    }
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
    let mut by_tenant: BTreeMap<Uuid, Vec<Uuid>> = BTreeMap::new();
    for key in &keys[..ready] {
        by_tenant.entry(key.owner.0).or_default().push(key.file);
    }
    let findings = GoalFindingRepository::builder().connection(tx).build();
    let reports = AgentFileReportRepository::builder().connection(tx).build();
    for (tenant, file_ids) in by_tenant {
        reports
            .delete_for_files(tenant, &file_ids)
            .await
            .map_err(storage_db)?;
        findings
            .clear_evidence_files(tenant, &file_ids)
            .await
            .map_err(storage_db)?;
    }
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

pub(super) async fn purge_time(
    tx: &DatabaseTransaction,
) -> Result<DateTime<FixedOffset>, StorageError> {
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

/// Queues rendition and version bytes for deletion without settling reservations.
///
/// Used when `end_store` will settle the pending store reservation once in the same transaction.
pub(super) async fn queue_version_bytes_for_deletion(
    tx: &DatabaseTransaction,
    rows: &[version::Model],
    class: PurgeClass,
    deadline: SystemTime,
) -> Result<(), AgentFileError> {
    if rows.is_empty() {
        return Ok(());
    }
    let now = purge_time(tx).await?;
    queue_version_locations(tx, rows, class, (deadline, now)).await
}

async fn cleanup_versions(
    tx: &DatabaseTransaction,
    settlement: &StorageSettlement<'_>,
    rows: &[version::Model],
    class: PurgeClass,
    (deadline, now): (SystemTime, DateTime<FixedOffset>),
) -> Result<(), AgentFileError> {
    if rows.is_empty() {
        return Ok(());
    }
    settlement
        .settle_versions(tx, rows, now.with_timezone(&Utc))
        .await?;
    queue_version_locations(tx, rows, class, (deadline, now)).await
}

async fn queue_version_locations(
    tx: &DatabaseTransaction,
    rows: &[version::Model],
    class: PurgeClass,
    (deadline, now): (SystemTime, DateTime<FixedOffset>),
) -> Result<(), AgentFileError> {
    let mut by_tenant = BTreeMap::<_, Vec<_>>::new();
    for row in rows {
        by_tenant.entry(row.tenant_id).or_default().push(row.id);
    }
    let jobs = RenderJobRepository::builder().connection(tx).build();
    for (tenant, ids) in by_tenant {
        let renditions = jobs.recorded_locations_for_versions(tenant, &ids).await?;
        queue_rendition_bytes(tx, &renditions, class, now).await?;
        jobs.delete_for_versions(tenant, &ids).await?;
    }
    let mut locations = Vec::new();
    let mut staged_texts = Vec::new();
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
        if row.completed_at.is_none()
            && let Some((_, content)) = staged_content(row)?
        {
            staged_texts.extend(prepared_text_location(&content));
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
    for chunk in staged_texts.chunks(RESULT_BATCH) {
        queue_erased_bytes(tx, chunk, class, now).await?;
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
    let record = row
        .task_id
        .or(row.goal_id)
        .or(row.knowledge_id)
        .unwrap_or(row.id);
    owning_scopes(tenant, row.space_id, record, row.id)
}

fn owning_scopes(tenant: Uuid, space: Uuid, record: Uuid, file: Uuid) -> Vec<Scope> {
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
            id: record,
        },
        Scope {
            kind: ScopeKind::File,
            id: file,
        },
    ]
}

pub(super) fn version_scopes(row: &version::Model) -> Vec<Scope> {
    let record = row
        .task_id
        .or(row.goal_id)
        .or(row.knowledge_id)
        .unwrap_or(row.file_id);
    let mut scopes = owning_scopes(row.tenant_id, row.space_id, record, row.file_id);
    scopes.push(Scope {
        kind: ScopeKind::Version,
        id: row.id,
    });
    scopes
}

pub(in crate::domain) async fn check_scopes<C: ConnectionTrait>(
    db: &C,
    row: &version::Model,
) -> Result<(), AgentFileError> {
    if let Some((code, erased_at)) = version_erasure(db, row).await? {
        let version = row
            .version_number
            .and_then(|n| u64::try_from(n).ok())
            .filter(|n| *n > 0);
        let by = load_remover_name(db, row.tenant_id, row.removed_by).await?;
        let tombstone_values = erased_values_with_by(version, erased_at, by.as_deref());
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
                let (task, parent, row) = checked_store(
                    OperationAccess::TaskRead(state, handle),
                    caller,
                    report.at.as_ref(),
                    report.store,
                    StoreCheck::Report,
                )
                .await?;
                if row.completed_at.is_none() && row.refused_at.is_none() {
                    if let Some(task) = &task {
                        check_file_report((state, handle), task, caller).await?;
                        check_report_name(&parent, &row)?;
                    } else if parent.goal_id.is_some() {
                        super::goals::preflight_goal_file_report(
                            (state, handle),
                            caller,
                            &parent,
                            &row,
                        )
                        .await
                        .map_err(goal_preflight_error)?;
                    }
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
) -> Result<(Option<space_task::Model>, file::Model, version::Model), AgentFileError> {
    state
        .run_read(
            caller,
            WriteOperation::CompleteAgentFile,
            store_target(at.as_ref(), store),
            async |handle| {
                checked_store(
                    OperationAccess::TaskRead(state, handle),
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
            if let Some(task) = &task {
                check_file_report((write.state(), write.handle()), task, caller).await?;
            }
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
) -> Result<(Option<space_task::Model>, version::Model), AgentFileError> {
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
) -> Result<(Option<space_task::Model>, file::Model, version::Model), AgentFileError> {
    let handle = access.handle();
    let tx = handle.transaction();
    handle
        .check_live_tenant(&caller.tenant_id)
        .await
        .map_err(SpaceAccessError::from)?;
    let candidate = store_row(tx, caller, store).await?;
    let parent = file_parent(tx, (candidate.tenant_id, candidate.file_id), None).await?;
    if let Some(at) = at {
        check_store_path(tx, caller, at, &parent).await?;
    }
    let completing = matches!(check, StoreCheck::Complete);
    if candidate.goal_id.is_some() || candidate.knowledge_id.is_some() {
        return check_goal_store(access, caller, at, (parent, candidate, completing)).await;
    }
    let (task, parent, row) =
        check_task_store(access, caller, at, (parent, candidate), check).await?;
    Ok((Some(task), parent, row))
}

async fn check_goal_store(
    access: OperationAccess<'_>,
    caller: &Caller,
    at: Option<&FileAt<'_>>,
    (parent, candidate, completing): (file::Model, version::Model, bool),
) -> Result<(Option<space_task::Model>, file::Model, version::Model), AgentFileError> {
    if caller.is_agent() {
        return Err(AgentFileError::NotFound);
    }
    check_store_owner(caller, &candidate)?;
    if matches!(access, OperationAccess::Write(_)) {
        lock_call_rows(access.handle().transaction(), &candidate).await?;
    }
    check_space(access, caller, &candidate.space_id.to_string(), WRITE_ROLES)
        .await
        .map_err(|error| match at {
            Some(_) => error.into(),
            None => unknown_file(error.into()),
        })?;
    check_store_owner(caller, &candidate)?;
    let handle = access.handle();
    let (parent, row) = lock_store(handle, parent, candidate, completing).await?;
    check_scopes(handle.transaction(), &row).await?;
    if let OperationAccess::Read(_) | OperationAccess::TaskRead(..) = access {
        preflight_store_hold(handle, &row).await?;
    }
    Ok((None, parent, row))
}

async fn check_task_store(
    access: OperationAccess<'_>,
    caller: &Caller,
    at: Option<&FileAt<'_>>,
    (parent, candidate): (file::Model, version::Model),
    check: StoreCheck,
) -> Result<(space_task::Model, file::Model, version::Model), AgentFileError> {
    let handle = access.handle();
    let tx = handle.transaction();
    let action = if caller.is_agent() {
        caller.agent()?;
        TaskAction::CompleteAgentFile
    } else {
        match check {
            StoreCheck::Part => TaskAction::AddFile,
            StoreCheck::Complete | StoreCheck::Report => TaskAction::CompletePersonFile,
        }
    };
    let own_task_id = candidate.task_id.ok_or(AgentFileError::NotFound)?;
    let own_task = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_id(&own_task_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let task_id = encode_task_id(own_task.random_id);
    let target = TaskTarget {
        path_space: at.map(|at| at.space),
        task_id: &task_id,
    }
    .check(action);
    let task = check_task(access, caller, target)
        .await
        .map_err(|error| match at {
            Some(_) => error.into(),
            None => unknown_file(error.into()),
        })?;
    check_store_owner(caller, &candidate)?;
    let completing = matches!(check, StoreCheck::Complete);
    let (parent, row) = lock_store(handle, parent, candidate, completing).await?;
    check_scopes(tx, &row).await?;
    if let OperationAccess::Read(_) | OperationAccess::TaskRead(..) = access {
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
        file_parent(tx, (candidate.tenant_id, parent.id), Some(LockType::Update)).await?
    } else {
        parent
    };
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let row = if lock
        && completing
        && candidate.completed_at.is_none()
        && parent.latest_version.is_some()
    {
        let previous = versions
            .latest_live_version((parent.tenant_id, parent.id))
            .await?
            .map(|(_, number)| number);
        versions.lock_for_completion(&candidate, previous).await?
    } else {
        versions
            .in_tenant_by_id(
                (candidate.tenant_id, candidate.id),
                lock.then_some(LockType::Update),
            )
            .await?
    }
    .ok_or(AgentFileError::NotFound)?;
    Ok((parent, row))
}

pub(in crate::domain) fn person_store_sign_in(caller: &Caller) -> Result<Uuid, CallerError> {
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

pub(in crate::domain) fn check_store_owner_pub(
    caller: &Caller,
    row: &version::Model,
) -> Result<(), AgentFileError> {
    check_store_owner(caller, row)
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

pub(in crate::domain) async fn preflight_store_hold(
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
        .in_tenant_by_id((tenant, id), None)
        .await?
        .filter(|row| row.restored_from.is_none())
        .ok_or(AgentFileError::NotFound)
}

pub(super) async fn file_parent(
    tx: &DatabaseTransaction,
    (tenant, id): (Uuid, Uuid),
    lock: Option<LockType>,
) -> Result<file::Model, AgentFileError> {
    AgentFileRepository::builder()
        .connection(tx)
        .build()
        .in_tenant_by_id((tenant, id), lock)
        .await?
        .ok_or(AgentFileError::NotFound)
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

pub(super) async fn content_address(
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

pub(in crate::domain) fn part_open(
    row: &version::Model,
    offset: u64,
) -> Result<bool, AgentFileError> {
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

pub(in crate::domain) fn ended_store_error(
    row: &version::Model,
    caller: &Caller,
    catalogs: &Catalogs,
) -> AgentFileError {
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
        (Some(SECRET_FOUND_CODE), Some(values)) => {
            let mut values = values.clone();
            let reader = if row.agent_id.is_none() {
                FileReader::Person
            } else {
                FileReader::Agent
            };
            values.insert("reader".to_owned(), Value::from(reader.as_str()));
            AgentFileError::SecretFound {
                detail: catalogs.stored(SECRET_FOUND_CODE, &values),
            }
        }
        (Some(SCAN_UNFINISHED_CODE), Some(values)) => AgentFileError::ScanUnfinished {
            detail: catalogs.stored(SCAN_UNFINISHED_CODE, values),
        },
        (Some(code), _) if code == AgentFileError::LargerThanDeclared.code() => {
            AgentFileError::LargerThanDeclared
        }
        (Some(code), Some(values))
            if code.starts_with("goal.")
                || code.starts_with("knowledge.")
                || code == "validation.failed"
                || code == "access.role_not_allowed"
                || code == "space.archived"
                || code == "space.held"
                || code == "not_found.generic" =>
        {
            if let Some(detail) = values.get("detail").and_then(Value::as_str) {
                #[expect(
                    clippy::disallowed_methods,
                    reason = "replays the refusal sentence stored when the goal report failed"
                )]
                let message = lorebay_messages::Message::verbatim(detail.to_owned());
                return AgentFileError::GoalRefused {
                    code: code.to_owned(),
                    detail: message,
                };
            }
            AgentFileError::StoreEnded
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
        && may_delete_upload(state, &row).await?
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
    match run_fenced_person_write(
        state,
        caller,
        WriteOperation::RefuseAgentFile,
        store_target(report.at.as_ref(), report.store),
        &FencedPersonStep::Refusal(report, refusal, fence),
    )
    .await?
    {
        FencedPersonOutcome::Refused(outcome) => Ok(*outcome),
        FencedPersonOutcome::Done | FencedPersonOutcome::GoalRefused(_) => {
            Err(AgentFileError::StoreEnded)
        }
    }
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
        && !check_extract_fence(write, row.id, fence).await?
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
        && may_delete_upload(state, &row).await?
        && let Err(error) = streams.blobs.delete(storage_key).await
    {
        tracing::warn!(%error, "ended store deletion failed");
    }
    Err(AgentFileError::LargerThanDeclared)
}

async fn may_delete_upload(
    state: &LibraryState,
    row: &version::Model,
) -> Result<bool, AgentFileError> {
    let window = state.restore_window().await?;
    let Some(keep_until) = window.keep_until else {
        return Ok(true);
    };
    if state.read_time() >= keep_until.to_utc() {
        return Ok(true);
    }
    // Keep objects for uploads begun before release until the retention window passes.
    Ok(window
        .released_at
        .is_some_and(|released| row.created_at.is_some_and(|at| at > released)))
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

pub(in crate::domain) async fn end_store(
    write: &mut Write<'_>,
    row: &version::Model,
    tenant: &str,
    refusal: (&str, Option<Value>),
    operation: WriteOperation,
) -> Result<(), AgentFileError> {
    if !end_knowledge_call_stores(
        write,
        row,
        tenant,
        (refusal.0, refusal.1.clone()),
        operation,
    )
    .await?
    {
        end_store_single(write, row, tenant, refusal, operation).await?;
    }
    Ok(())
}

pub(in crate::domain) async fn end_store_single(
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
    model.attach_call = Set(None);
    AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .update(model)
        .await?;
    RenderJobRepository::builder()
        .connection(write.transaction())
        .build()
        .delete_extract_for_version(row.tenant_id, row.id)
        .await?;
    let origin = if operation == WriteOperation::EndAbandonedStores {
        StorageOrigin::EndAbandonedStores
    } else {
        StorageOrigin::Inline
    };
    write.settle_store(row.id, None, origin).await?;
    if row.knowledge_id.is_some() {
        write.finish_without_record();
    } else {
        write.record_metadata(
            operation,
            tenant,
            vec![ended_store_refs(row)],
            BTreeMap::from([("store_id".to_owned(), json!(row.id))]),
        );
    }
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
    let live_tenant = lock_live_job_tenant(tx, tenant)
        .await
        .map_err(SpaceAccessError::from)?;
    if live_tenant && let Some(candidate) = repo.by_id(id, false).await? {
        lock_call_rows(tx, &candidate).await?;
    }
    let row = if live_tenant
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

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(super) struct PreparedText {
    #[serde(
        serialize_with = "serialize_text_location",
        deserialize_with = "deserialize_text_location"
    )]
    pub(super) location: Location,
    pub(super) plain_size: u64,
    pub(super) hidden_runs: u64,
    pub(super) lines: Option<u64>,
    pub(super) visibility_verified: bool,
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
        visibility_verified: false,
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

#[derive(Clone, Debug, Deserialize, Serialize)]
pub(in crate::domain) struct PreparedVersion {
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
    let file = refusal_file(input.row, input.name);
    let (scanned, extracted) = if let Some(error) = outcome.verdict.refusal(&file) {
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
    file_parent(
        write.transaction(),
        (candidate.tenant_id, candidate.file_id),
        Some(LockType::Update),
    )
    .await?;
    let row = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .in_tenant_by_id((candidate.tenant_id, candidate.id), Some(LockType::Update))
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

pub(super) async fn read_texts_object(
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

pub(super) fn refusal_file(row: &version::Model, stored_name: &str) -> RefusalFile {
    RefusalFile {
        name: row.chosen_name.as_deref().unwrap_or(stored_name).to_owned(),
        reader: if row.agent_id.is_none() {
            FileReader::Person
        } else {
            FileReader::Agent
        },
    }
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

pub(in crate::domain) fn received(row: &version::Model) -> Result<u64, AgentFileError> {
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

/// Copies the newest kept version onto its already-locked parent after a scrub.
pub(super) async fn refresh_current_version(
    tx: &DatabaseTransaction,
    (tenant, file): (Uuid, Uuid),
) -> Result<(), DbErr> {
    let files = AgentFileRepository::builder().connection(tx).build();
    let parent = files
        .in_tenant_by_id((tenant, file), None)
        .await?
        .ok_or_else(|| DbErr::Type("Missing file".into()))?;
    refresh_current_versions(tx, &[parent]).await
}

pub(super) async fn refresh_current_versions(
    tx: &DatabaseTransaction,
    parents: &[file::Model],
) -> Result<(), DbErr> {
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let mut current = versions.latest_live_for_files(parents).await?;
    let task_ids: Vec<_> = current
        .values()
        .filter(|row| row.state.as_deref() == Some(FileVersionState::Superseded.as_str()))
        .filter_map(|row| row.task_id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let tasks: BTreeMap<_, _> = TaskRepository::builder()
        .connection(tx)
        .build()
        .by_ids(&task_ids)
        .await?
        .into_iter()
        .map(|task| (task.id, task))
        .collect();
    let files = AgentFileRepository::builder().connection(tx).build();
    // Kept versions have different state and parent fields, so their updates remain individual.
    for parent in parents {
        let row = match current.remove(&parent.id) {
            Some(row) => Some(restore_current_version_state(&versions, parent, row, &tasks).await?),
            None => None,
        };
        let agent_id = row
            .as_ref()
            .and_then(|row| row.agent_id.or(row.restored_agent_id));
        let summary = row.as_ref().and_then(|row| row.summary.clone());
        let role = row.as_ref().and_then(|row| row.role.clone());
        let completed_at = row.and_then(|row| row.completed_at);
        if parent.agent_id == agent_id
            && parent.summary == summary
            && parent.role == role
            && parent.completed_at == completed_at
        {
            continue;
        }
        let mut active = parent.clone().into_active_model();
        active.agent_id = Set(agent_id);
        active.summary = Set(summary);
        active.role = Set(role);
        active.completed_at = Set(completed_at);
        files.update(active).await?;
    }
    Ok(())
}

async fn restore_current_version_state(
    versions: &AgentFileVersionRepository<'_, DatabaseTransaction>,
    parent: &file::Model,
    row: version::Model,
    tasks: &BTreeMap<Uuid, space_task::Model>,
) -> Result<version::Model, DbErr> {
    if row.state.as_deref() != Some(FileVersionState::Superseded.as_str()) {
        return Ok(row);
    }
    let state = match parent.task_id {
        Some(task_id) => {
            let task = tasks.get(&task_id);
            if task.is_some_and(|task| task.state == super::TaskState::Done.as_str()) {
                FileVersionState::Final
            } else {
                FileVersionState::Draft
            }
        }
        None => FileVersionState::Final,
    };
    let mut active = row.into_active_model();
    active.state = Set(Some(state.as_str().to_owned()));
    versions.update(active).await
}

pub(in crate::domain) fn new_multipart_json() -> Result<Value, AgentFileError> {
    serde_json::to_value(Multipart::new()?).map_err(|error| AgentFileError::Internal(error.into()))
}

pub(in crate::domain) async fn goal_upload_address(
    handle: OperationHandle<'_>,
    caller: &Caller,
    parent: &file::Model,
    version: &version::Model,
    state: &LibraryState,
) -> Result<String, AgentFileError> {
    let base = &state.settings().authorization_server;
    let _ = handle;
    let _ = caller;
    Ok(format!(
        "{}/v1/namespaces/{}/spaces/{}/files/{}/upload?store={}",
        base.trim_end_matches('/'),
        version.tenant_id,
        version.space_id,
        parent.id,
        version.id
    ))
}

fn goal_preflight_error(error: crate::GoalError) -> AgentFileError {
    match error {
        crate::GoalError::File(file_error) => file_error,
        crate::GoalError::Access(error) => AgentFileError::Access(error.into()),
        crate::GoalError::Caller(error) => AgentFileError::Caller(error),
        crate::GoalError::Tenant(error) => AgentFileError::Tenant(error),
        crate::GoalError::Database(error) => AgentFileError::Database(error),
        crate::GoalError::Internal(error) => AgentFileError::Internal(error),
        other => AgentFileError::GoalRefused {
            code: goal_error_code(&other).to_owned(),
            detail: other.message(),
        },
    }
}

fn goal_error_code(error: &crate::GoalError) -> &'static str {
    match error {
        crate::GoalError::CheckChanged(_) => "goal.check_changed",
        crate::GoalError::StateInvalid(_) => "goal.state_invalid",
        crate::GoalError::NotFound => "not_found.generic",
        crate::GoalError::RoleNotAllowed(_) => "access.role_not_allowed",
        _ => "validation.failed",
    }
}

pub(in crate::domain) async fn publish_goal_file(
    write: &mut Write<'_>,
    caller: &Caller,
    (parent, row): (file::Model, version::Model),
    (check_name, reported_at, content, fence): (String, i64, PreparedVersion, Option<ExtractFence>),
) -> Result<(file::Model, version::Model), AgentFileError> {
    let mut parent = parent.into_active_model();
    parent.file_name = Set(Some(check_name.clone()));
    parent.check_name = Set(Some(check_name));
    let parent = AgentFileRepository::builder()
        .connection(write.transaction())
        .build()
        .update(parent)
        .await?;
    let mut row = row.into_active_model();
    row.attach_call = Set(None);
    let row = AgentFileVersionRepository::builder()
        .connection(write.transaction())
        .build()
        .update(row)
        .await?;
    let size = received(&row)?;
    let (parent, row) =
        publish_person_attachment(write, (parent, row), (reported_at, content, fence)).await?;
    record_file_uploaded(write, caller, &parent, row.version_number, size);
    Ok((parent, row))
}

pub(super) async fn publish_person_attachment(
    write: &mut Write<'_>,
    (parent, row): (file::Model, version::Model),
    (reported_at, content, fence): (i64, PreparedVersion, Option<ExtractFence>),
) -> Result<(file::Model, version::Model), AgentFileError> {
    let location = version_location(stored_key(&row)?)?.ok_or(AgentFileError::NotFound)?;
    lock_scope_for_publish(write.transaction(), &scope_chain(&row)?).await?;
    if let Some(fence) = fence
        && !check_extract_fence(write, row.id, fence).await?
    {
        return Err(AgentFileError::StoreEnded);
    }
    if !take_bytes(write.transaction(), &location).await? {
        return Err(AgentFileError::StoreEnded);
    }
    let id = row.id;
    let size = received(&row)?;
    let (parent, row) = persist_completed_file(
        write.transaction(),
        parent,
        row,
        (reported_at, FileVersionState::Final),
        content,
    )
    .await?;
    write
        .settle_store(id, Some(size), StorageOrigin::Inline)
        .await?;
    Ok((parent, row))
}

pub(in crate::domain) async fn create_attachment_store(
    write: &mut Write<'_>,
    streams: &FileStreams,
    caller: &Caller,
    (space_id, parent, store_id): (Uuid, AttachmentParent, Uuid),
    (file_name, size, attach_call, expires): (crate::AgentFileName, u64, Value, Option<SystemTime>),
) -> Result<(file::Model, version::Model), AgentFileError> {
    let tenant_id = require_stored_id(&caller.tenant_id)?;
    let location = Location::new(
        &streams.root,
        &Scope {
            kind: ScopeKind::Tenant,
            id: tenant_id,
        },
        ObjectKind::Versions,
        Uuid::now_v7(),
    )?;
    let expires = expires.unwrap_or_else(|| {
        SystemTime::now() + write.state().settings().core.files.unfinished_upload
    });
    let store = version::ActiveModel {
        id: Set(store_id),
        person_sign_in_id: Set(Some(person_store_sign_in(caller)?)),
        storage_key: Set(Some(location.as_str().to_owned())),
        declared_size: Set(Some(size as i64)),
        received: Set(Some(0)),
        expires_at: Set(Some(DateTime::<Utc>::from(expires).fixed_offset())),
        multipart: Set(Some(new_multipart_json()?)),
        ..Default::default()
    };
    let (file, version) = insert_attachment_registration(
        write,
        caller,
        AttachmentRegistration {
            tenant_id,
            space_id,
            parent,
            file_name,
            store,
            attach_call,
        },
    )
    .await?;
    check_scopes(write.transaction(), &version).await?;
    record_bytes(write.transaction(), &location, PurgeClass::Hour, expires).await?;
    Ok((file, version))
}

pub(in crate::domain) async fn goal_store_answer(
    handle: OperationHandle<'_>,
    caller: &Caller,
    state: &LibraryState,
    (parent, row): (&file::Model, &version::Model),
) -> Result<AgentFileStore, AgentFileError> {
    let upload = goal_upload_address(handle, caller, parent, row, state).await?;
    let scanning = is_store_scanning(handle.transaction(), row.id).await?;
    let store_state = if scanning { "scanning" } else { "open" };
    Ok(AgentFileStore::builder()
        .id(row.id.to_string())
        .key(format_key(KeyKind::File, parent.number))
        .short_link(super::short_links::short_link(
            state.settings(),
            super::short_links::LinkKind::File,
            &parent.link_token,
        ))
        .file_id(parent.id.to_string())
        .version(None)
        .space_id(row.space_id.to_string())
        .namespace_id(row.tenant_id.to_string())
        .task_id(None)
        .goal_id(parent.goal_id.map(|id| id.to_string()))
        .check_id(parent.check_id.map(|id| id.to_string()))
        .knowledge_id(parent.knowledge_id.map(|id| id.to_string()))
        .upload(upload)
        .state(store_state)
        .declared_size(stored_declared_size(row)?)
        .received(received(row)?)
        .expires_at(stored_expires_at(row)?)
        .task_title(None)
        .build())
}

async fn read_started_goal_file(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (parent, row): (file::Model, version::Model),
) -> Result<StartedAgentFile, AgentFileError> {
    if row.completed_at.is_some() || row.version_number.is_some() {
        let finding = GoalFindingRepository::builder()
            .connection(handle.transaction())
            .build()
            .by_evidence_file(row.tenant_id, parent.id)
            .await?
            .ok_or(AgentFileError::NotFound)?;
        let recorded = super::goals::read_finding_in_tx(handle, state, caller, finding)
            .await
            .map_err(goal_preflight_error)?;
        return Ok(StartedAgentFile::Finding(Box::new(recorded)));
    }
    if row.refused_at.is_some() {
        return Err(ended_store_error(&row, caller, &state.settings().catalogs));
    }
    preflight_store_hold(handle, &row).await?;
    part_open(&row, received(&row)?)?;
    Ok(StartedAgentFile::Open(
        goal_store_answer(handle, caller, state, (&parent, &row)).await?,
    ))
}

async fn read_started_knowledge_file(
    state: &LibraryState,
    handle: OperationHandle<'_>,
    caller: &Caller,
    (parent, row): (file::Model, version::Model),
) -> Result<StartedAgentFile, AgentFileError> {
    if row.refused_at.is_some() {
        return Err(ended_store_error(&row, caller, &state.settings().catalogs));
    }
    if row.completed_at.is_some() {
        let result = replay_knowledge_upload((state, handle), caller, (&parent, &row))
            .await
            .map_err(super::knowledge_files::upload_file_error)?;
        return Ok(StartedAgentFile::Knowledge(Box::new(result)));
    }
    if is_staged(&row) {
        return Ok(StartedAgentFile::Staged(
            goal_store_answer(handle, caller, state, (&parent, &row)).await?,
        ));
    }
    preflight_store_hold(handle, &row).await?;
    part_open(&row, received(&row)?)?;
    Ok(StartedAgentFile::Open(
        goal_store_answer(handle, caller, state, (&parent, &row)).await?,
    ))
}

/// What `remove_file` returns when a check file version is removed (or already removed).
#[derive(Clone, Debug, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RemoveFileOutcome {
    pub namespace_id: Uuid,
    pub space_id: Uuid,
    pub file_id: Uuid,
    pub key: String,
    pub name: String,
    pub goal_id: Uuid,
    pub check_id: Uuid,
    pub finding_id: Option<Uuid>,
    pub tombstone: String,
    pub tombstone_code: String,
    pub tombstone_values: serde_json::Map<String, Value>,
    #[serde(skip_serializing)]
    pub erasure_entry_id: Option<Uuid>,
}

const FILE_VERSION_REMOVAL: &str = "core.file_version_removal";

#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct FileRemovalPart {
    tenant_id: Uuid,
    version_id: Uuid,
    removed_by: Uuid,
    removed_at_millis: i64,
}

struct FileVersionRemovalPurge {
    entitlements: Arc<dyn Entitlements>,
}

pub(super) async fn replay_file_version_removals(
    tx: &DatabaseTransaction,
    entitlements: &dyn Entitlements,
    tenant_id: Uuid,
    mut rows: Vec<version::Model>,
    (removed_by, at): (Uuid, DateTime<FixedOffset>),
) -> Result<Option<String>, StorageError> {
    rows.retain(|row| row.erased_at.is_none());
    if rows.is_empty() {
        return Ok(None);
    }
    let now = purge_time(tx).await?;
    cleanup_versions(
        tx,
        &StorageSettlement {
            entitlements,
            job: None,
        },
        &rows,
        PurgeClass::Hour,
        (SystemTime::now(), now),
    )
    .await
    .map_err(storage_err)?;
    let ids = rows
        .iter()
        .filter(|row| row.version_number.is_some())
        .map(|row| row.id)
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Ok(None);
    }
    let (actor, actor_display) = replay_actor(tx, tenant_id, removed_by).await?;
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .scrub_erased_many((tenant_id, &ids), (at, FILE_GONE_REMOVED), actor)
        .await
        .map_err(storage_db)?;
    Ok(actor_display)
}

async fn replay_actor(
    tx: &DatabaseTransaction,
    tenant_id: Uuid,
    removed_by: Uuid,
) -> Result<(Option<Uuid>, Option<String>), StorageError> {
    let person = PersonRepository::builder()
        .connection(tx)
        .build()
        .by_id(&tenant_id.to_string(), &removed_by.to_string())
        .await
        .map_err(storage_db)?;
    Ok(person.map_or((None, None), |person| (Some(removed_by), Some(person.name))))
}

fn storage_err(error: AgentFileError) -> StorageError {
    match error {
        AgentFileError::Storage(error) => error,
        AgentFileError::Database(error) => storage_db(error),
        error => StorageError::Other(error.into()),
    }
}

impl PurgeFunction for FileVersionRemovalPurge {
    fn name(&self) -> &'static str {
        FILE_VERSION_REMOVAL
    }

    fn scope_kind(&self) -> ScopeKind {
        ScopeKind::Version
    }

    fn cause(&self) -> ErasureCause {
        ErasureCause::Removal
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

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            if let Some(part) = request.part {
                self.replay(tx, part).await?;
            }
            Ok(PurgeStep {
                done: true,
                last_key: None,
            })
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            let part: FileRemovalPart =
                serde_json::from_value(part.clone()).map_err(|_| StorageError::Corrupt)?;
            let at = stored_time(part.removed_at_millis).map_err(storage_db)?;
            let versions = AgentFileVersionRepository::builder().connection(tx).build();
            let Some(row) = versions
                .by_id(part.version_id, true)
                .await
                .map_err(storage_db)?
            else {
                return Ok(());
            };
            if row.tenant_id != part.tenant_id || row.erased_at.is_some() {
                return Ok(());
            }
            let actor_display = replay_file_version_removals(
                tx,
                self.entitlements.as_ref(),
                part.tenant_id,
                vec![row.clone()],
                (part.removed_by, at),
            )
            .await?;
            if row.version_number.is_none() {
                if row.completed_at.is_none() && row.refused_at.is_none() {
                    let mut model = row.into_active_model();
                    model.refused_at = Set(Some(at));
                    model.end_code = Set(Some(AgentFileError::StoreEnded.code().to_owned()));
                    model.attach_call = Set(None);
                    versions.update(model).await.map_err(storage_db)?;
                }
                return Ok(());
            }
            let values = erased_values_with_by(None, Some(at), actor_display.as_deref());
            let tombstone = gone_line(FILE_GONE_REMOVED, &values).english();
            super::goals::refresh_goal_request_for_removed_file(
                tx,
                (row.tenant_id, row.space_id, row.file_id),
                &tombstone,
            )
            .await
            .map_err(|err| StorageError::Other(err.into()))
        }
        .boxed()
    }
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct CheckFileRemoval {
    space: space::Model,
    authorized: AuthorizedSpace,
    goal: space_goal::Model,
    goal_id: Uuid,
    check_id: Uuid,
    parent: file::Model,
    version: version::Model,
    finding_id: Option<Uuid>,
    key: String,
    name: String,
    person_id: Uuid,
}

type RemovalErasure = (
    Option<DateTime<FixedOffset>>,
    Option<Uuid>,
    Option<lorebay_storage::ErasureRecord>,
);

/// Removes a file attached to a check, freeing its bytes and quota at once and leaving its tombstone.
pub async fn remove_file(
    write: &mut Write<'_>,
    caller: &Caller,
    at: FileAt<'_>,
    confirm: bool,
) -> Result<RemoveFileOutcome, AgentFileError> {
    write
        .begin_operation(
            caller,
            WriteOperation::RemoveFile,
            CallTarget::Space(at.space),
        )
        .await??;
    caller.person()?;
    let target = lock_check_file_for_removal(write, caller, at).await?;
    if !confirm {
        let preview = build_remove_preview(write.transaction(), &target).await?;
        return Err(AgentFileError::RemovePreview { preview });
    }
    let (erased_at, remover_id, erasure) = if target.version.erased_at.is_some() {
        already_erased_removal(write, &target.version).await?
    } else {
        erase_check_file_version(write, caller, &target).await?
    };
    let erasure_entry_id = erasure.as_ref().map(|record| record.entry_id);
    if let Some(record) = erasure {
        write.record_erasure(record);
    }
    let by = load_remover_name(write.transaction(), target.parent.tenant_id, remover_id).await?;
    let tombstone_values = erased_values_with_by(None, erased_at, by.as_deref());
    let tombstone = gone_line(FILE_GONE_REMOVED, &tombstone_values).english();
    Ok(RemoveFileOutcome {
        namespace_id: target.parent.tenant_id,
        space_id: target.space.id,
        file_id: target.parent.id,
        key: target.key,
        name: target.name,
        goal_id: target.goal_id,
        check_id: target.check_id,
        finding_id: target.finding_id,
        tombstone,
        tombstone_code: FILE_GONE_REMOVED.to_owned(),
        tombstone_values,
        erasure_entry_id,
    })
}

async fn authorize_removal_member(
    write: &mut Write<'_>,
    caller: &Caller,
    space_ref: &str,
) -> Result<AuthorizedSpace, AgentFileError> {
    let mut authorized =
        check_space_membership(write.access(), caller, space_ref, READ_ROLES, true).await?;
    // Lock the caller's membership before the goal lock so a concurrent demotion cannot race authorization.
    let member = MemberRepository::builder()
        .connection(write.transaction())
        .build()
        .share_person(authorized.space.id, caller.person_id())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    authorized.role = SpaceRole::try_from(member.role.as_str()).map_err(anyhow::Error::from)?;
    if !WRITE_ROLES.contains(&authorized.role) {
        let refusal = local_viewer_refusal(write.transaction(), caller, &authorized.space)
            .await?
            .unwrap_or(SpaceAccessError::PermissionRequired);
        return Err(refusal.into());
    }
    Ok(authorized)
}

async fn lock_check_file_for_removal(
    write: &mut Write<'_>,
    caller: &Caller,
    at: FileAt<'_>,
) -> Result<CheckFileRemoval, AgentFileError> {
    let authorized = authorize_removal_member(write, caller, at.space).await?;
    let space = open_space(
        write,
        authorized.space.id,
        SpaceEntry::Target(authorized.role),
    )
    .await?;
    let files = AgentFileRepository::builder()
        .connection(write.transaction())
        .build();
    let parent = files
        .in_space(
            &space.id.to_string(),
            ItemRef::parse(KeyKind::File, at.file),
        )
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let (goal_id, check_id) = removal_check_ids(&files, &parent, caller, authorized.role).await?;
    let goal = GoalRepository::builder()
        .connection(write.transaction())
        .build()
        .lock_in_space(space.id, &goal_id.to_string())
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let parent = files
        .lock_by_id(parent.id)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let (version, finding) = lock_latest_version_and_finding(write.transaction(), &parent).await?;
    let person_id = check_remove_permission(caller, authorized.role, &version, finding.as_ref())?;
    let key = format_key(KeyKind::File, parent.number);
    let name = parent
        .check_name
        .clone()
        .or_else(|| parent.file_name.clone())
        .unwrap_or_default();
    Ok(CheckFileRemoval {
        space,
        authorized,
        goal,
        goal_id,
        check_id,
        parent,
        version,
        finding_id: finding.map(|f| f.id),
        key,
        name,
        person_id,
    })
}

async fn removal_check_ids(
    files: &AgentFileRepository<'_, DatabaseTransaction>,
    parent: &file::Model,
    caller: &Caller,
    role: SpaceRole,
) -> Result<(Uuid, Uuid), AgentFileError> {
    if let Some(ids) = parent.goal_id.zip(parent.check_id) {
        return Ok(ids);
    }
    check_attachment_access(files, (caller, role), parent).await?;
    Err(AgentFileError::NotCheckFile)
}

async fn lock_latest_version_and_finding(
    tx: &DatabaseTransaction,
    parent: &file::Model,
) -> Result<(version::Model, Option<space_goal_finding::Model>), AgentFileError> {
    let latest_num = parent.latest_version.ok_or(AgentFileError::NotFound)?;
    let versions = AgentFileVersionRepository::builder().connection(tx).build();
    let version = versions
        .by_file_and_number(parent.id, latest_num)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let version = versions
        .by_id(version.id, true)
        .await?
        .ok_or(AgentFileError::NotFound)?;
    let finding = GoalFindingRepository::builder()
        .connection(tx)
        .build()
        .by_evidence_file(parent.tenant_id, parent.id)
        .await?;
    Ok((version, finding))
}

fn check_remove_permission(
    caller: &Caller,
    role: crate::SpaceRole,
    version: &version::Model,
    finding: Option<&space_goal_finding::Model>,
) -> Result<Uuid, AgentFileError> {
    let attacher = version
        .person_id
        .or_else(|| finding.map(|row| row.person_id));
    let person_id = require_stored_id(caller.person_id())?;
    let is_lead = matches!(role, crate::SpaceRole::Owner | crate::SpaceRole::Admin);
    if !is_lead && attacher != Some(person_id) {
        return Err(SpaceAccessError::PermissionRequired.into());
    }
    Ok(person_id)
}

async fn build_remove_preview(
    tx: &DatabaseTransaction,
    target: &CheckFileRemoval,
) -> Result<Vec<lorebay_problem::PreviewItem>, AgentFileError> {
    let mut preview = vec![lorebay_problem::PreviewItem::Record(
        [
            ("kind".into(), json!("file")),
            ("id".into(), json!(target.parent.id)),
            ("namespace_id".into(), json!(target.parent.tenant_id)),
            ("key".into(), json!(target.key)),
            ("name".into(), json!(target.name)),
            ("space_id".into(), json!(target.space.id)),
            ("goal_id".into(), json!(target.goal_id)),
            ("check_id".into(), json!(target.check_id)),
        ]
        .into_iter()
        .collect(),
    )];
    let Some(finding_id) = target.finding_id else {
        return Ok(preview);
    };
    let goal_key = GoalRepository::builder()
        .connection(tx)
        .build()
        .by_id(&target.goal_id.to_string())
        .await?
        .map(|g| format_key(KeyKind::Goal, g.number));
    let check_key = GoalCheckRepository::builder()
        .connection(tx)
        .build()
        .for_goal(target.goal_id)
        .await?
        .into_iter()
        .find(|c| c.id == target.check_id)
        .map(|c| format_key(KeyKind::Check, c.number));
    preview.push(lorebay_problem::PreviewItem::Record(
        [
            ("kind".into(), json!("finding")),
            ("id".into(), json!(finding_id)),
            ("goal_key".into(), json!(goal_key)),
            ("check_key".into(), json!(check_key)),
        ]
        .into_iter()
        .collect(),
    ));
    Ok(preview)
}

async fn already_erased_removal(
    write: &mut Write<'_>,
    version: &version::Model,
) -> Result<RemovalErasure, AgentFileError> {
    let pending = lorebay_storage::unjournaled_entry_for_scope(
        write.transaction(),
        version.tenant_id,
        Scope {
            kind: ScopeKind::Version,
            id: version.id,
        },
        ErasureCause::Removal,
    )
    .await
    .map_err(anyhow::Error::from)?;
    write.finish_without_record();
    Ok((version.erased_at, version.removed_by, pending))
}

async fn erase_check_file_version(
    write: &mut Write<'_>,
    caller: &Caller,
    target: &CheckFileRemoval,
) -> Result<RemovalErasure, AgentFileError> {
    let erased = erase_person_file_version(write, &target.version, target.person_id).await?;
    let mut refs = agent_file_refs(&target.parent);
    refs.version = target.version.version_number;
    write.record_metadata(
        WriteOperation::RemoveFile,
        &caller.tenant_id,
        vec![refs],
        BTreeMap::from([
            ("version".into(), json!(target.version.version_number)),
            ("goal_id".into(), json!(target.goal_id)),
            ("check_id".into(), json!(target.check_id)),
        ]),
    );
    super::goals::refresh_goal_request(write, caller, &target.authorized, &target.goal)
        .await
        .map_err(goal_preflight_error)?;
    Ok(erased)
}

pub(super) async fn erase_person_file_version(
    write: &Write<'_>,
    row: &version::Model,
    person_id: Uuid,
) -> Result<RemovalErasure, AgentFileError> {
    erase_person_file_version_in(write.transaction(), write, row, person_id).await
}

pub(super) async fn erase_person_file_version_in(
    tx: &DatabaseTransaction,
    write: &Write<'_>,
    row: &version::Model,
    person_id: Uuid,
) -> Result<RemovalErasure, AgentFileError> {
    let removed_at_millis = now_millis()?;
    let at = stored_time(removed_at_millis)?;
    cleanup_file_versions(
        tx,
        write.entitlements(),
        from_ref(row),
        PurgeClass::Hour,
        SystemTime::now(),
    )
    .await?;
    AgentFileVersionRepository::builder()
        .connection(tx)
        .build()
        .scrub_erased_with_actor(
            row.clone(),
            at,
            FILE_GONE_REMOVED.to_owned(),
            Some(person_id),
        )
        .await?;
    let erasure = lorebay_storage::Erasure {
        covers_record: None,
        scope: Scope {
            kind: ScopeKind::Version,
            id: row.id,
        },
        tenant_id: Some(row.tenant_id),
        space_id: Some(row.space_id),
        cause: ErasureCause::Removal,
        class: PurgeClass::Hour,
    };
    let part = FileRemovalPart {
        tenant_id: row.tenant_id,
        version_id: row.id,
        removed_by: person_id,
        removed_at_millis,
    };
    let parts = BTreeMap::from([(FILE_VERSION_REMOVAL.into(), json!(part))]);
    let journal = write.personal_context_erasure()?;
    let record = lorebay_storage::erase(tx, journal.registry(), &[erasure], &parts)
        .await
        .map_err(anyhow::Error::from)?;
    Ok((Some(at), Some(person_id), Some(record)))
}

fn serialize_text_location<S: serde::Serializer>(
    location: &Location,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(location.as_str())
}

fn deserialize_text_location<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Location, D::Error> {
    let value = String::deserialize(deserializer)?;
    text_location(&value)
        .map_err(DeserializeError::custom)?
        .ok_or_else(|| DeserializeError::custom("Invalid prepared text location"))
}

pub(super) fn staged_content(
    row: &version::Model,
) -> Result<Option<(i64, PreparedVersion)>, AgentFileError> {
    let Some(staged) = row.attach_call.as_ref().and_then(|call| call.get("staged")) else {
        return Ok(None);
    };
    let at = staged
        .get("reported_at")
        .and_then(Value::as_i64)
        .ok_or(StorageError::Corrupt)?;
    let content =
        serde_json::from_value(staged.get("content").ok_or(StorageError::Corrupt)?.clone())
            .map_err(|error| DbErr::Json(error.to_string()))?;
    Ok(Some((at, content)))
}

pub(super) fn prepared_text_location(content: &PreparedVersion) -> Option<Location> {
    content.extracted.as_ref().map(|text| text.location.clone())
}

pub(super) async fn keep_staged_text(
    tx: &DatabaseTransaction,
    row: &version::Model,
    content: &PreparedVersion,
) -> Result<(), AgentFileError> {
    if let Some(location) = prepared_text_location(content) {
        lock_scope_for_publish(tx, &scope_chain(row)?).await?;
        if !take_bytes(tx, &location).await? {
            return Err(AgentFileError::StoreEnded);
        }
        record_bytes_many(
            tx,
            from_ref(&location),
            PurgeClass::Hour,
            row.expires_at.ok_or(AgentFileError::StoreEnded)?.into(),
            purge_time(tx).await?,
        )
        .await?;
    }
    Ok(())
}
