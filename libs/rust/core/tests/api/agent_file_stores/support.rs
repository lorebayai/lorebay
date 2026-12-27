use lorebay_core::StorageOrigin;
use lorebay_messages::Message;
use lorebay_storage::Settings as StorageSettings;
use std::ops::Range;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;
use std::{env, fs};

use chrono::{DateTime, Utc};
use futures_util::{FutureExt, StreamExt, TryStream, TryStreamExt, future::BoxFuture, stream};
use lorebay_core::{
    AgentFileCompleted, AgentFileDetail, ByteRange, CreatedTask, Event, EventLog, EventWake,
    FILE_UPLOADED, FileAt, FileDetailBody, FileSettings, comment_purge_functions, consumers,
    file_location_owners, file_purge_functions, render_job_location_owners,
    render_job_purge_functions,
};
use lorebay_core::{
    AgentFileContent, AgentFileError, AgentFileStore, AllowAll, Allowance, Caller, Entitlements,
    EntitlementsCapabilities, FileContentRead, FileStreams, FreedBytes, LibraryState, Limit,
    LimitSubject, NewAgentFileStore, Preview, Refusal, RefusalKind, StoreAsk, StorePart,
    StoreProgress, StoreReport, WriteAsk, WriteOperation, put_agent_file_part,
    read_agent_file_content, report_agent_file, start_agent_file_store,
};
use lorebay_database::Database;
use lorebay_renderer::PreviewKind;
use lorebay_storage::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, Erasure, ErasureCause, ErasureParts,
    ErasureRegistry, JournalPage, Part, PurgeClass, Scope, StorageError, Upload, erase,
    purge_functions,
};
use lorebay_storage::{
    BlobStoreKind, Config, LocalKeyFile, Root, S3Config, ScopeKeys, default_blob_store,
};
use lorebay_testkit::object_store::{TestObjectStore, object_store};
use lorebay_types::Clock;
use lorebay_types::Parts;
use lorebay_types::SystemClock;
use sea_orm::sea_query::{Alias, ColumnDef, Expr, Query, Table};
use sea_orm::{
    ConnectionTrait, DatabaseConnection, DatabaseExecutor, DatabaseTransaction, TransactionTrait,
};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{Fixture, Gate, SPACE, TENANT_ID, agent_file_input, target, wait_for_events};

pub struct Directory(pub PathBuf);
pub struct StoreFixture {
    pub fixture: Fixture,
    pub runtime: Database,
    pub blobs: Arc<dyn BlobStore>,
    pub streams: FileStreams,
}

#[derive(Default)]
pub struct StoresRecorded {
    pub fail_settle: bool,
    pub refuse_reports: bool,
    pub refuse_stores: bool,
    /// Shows a storage limit of `(used, included)` bytes.
    pub storage_limit: Option<(u64, u64)>,
    pub receipt_table: Option<Alias>,
    pub checked: Mutex<Vec<(Uuid, u64, Caller)>>,
    pub settled: Mutex<Vec<(Uuid, Option<u64>)>>,
    pub freed: Mutex<Vec<FreedBytes>>,
    pub origins: Mutex<Vec<(Uuid, StorageOrigin)>>,
}
pub struct FixedClock(pub SystemTime);
pub struct LostPart {
    pub inner: Arc<dyn BlobStore>,
    pub fail: AtomicBool,
    pub calls: AtomicUsize,
    pub aborts: AtomicUsize,
    pub erase_on_create: Option<(DatabaseConnection, Scope)>,
    pub before_read: Option<Arc<Gate>>,
}
impl Directory {
    pub fn new() -> Self {
        let path = env::temp_dir().join(format!("lorebay-files-{}", Uuid::now_v7()));
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl StoresRecorded {
    pub fn durable() -> Self {
        Self {
            receipt_table: Some(Alias::new(RECEIPTS)),
            ..Self::default()
        }
    }
}

impl Entitlements for StoresRecorded {
    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn allow<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        if self.refuse_reports {
            return async {
                Ok(Allowance::Refused(Refusal {
                    kind: RefusalKind::Limit,
                    code: "test.refused",
                    sentence: Message::verbatim("The report limit was reached."),
                    members: Default::default(),
                }))
            }
            .boxed();
        }
        AllowAll.allow(tx, ask)
    }
    fn audit_enabled<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        tenant: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, anyhow::Result<bool>> {
        AllowAll.audit_enabled(db, tenant, at)
    }
    fn capabilities(&self) -> EntitlementsCapabilities {
        if self.refuse_reports {
            return EntitlementsCapabilities {
                operations: &[WriteOperation::CompleteAgentFile],
                ..AllowAll.capabilities()
            };
        }
        EntitlementsCapabilities {
            limits_shown: self.storage_limit.is_some(),
            ..AllowAll.capabilities()
        }
    }
    fn limits<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        subject: LimitSubject<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Vec<Limit>>> {
        let Some((used, included)) = self.storage_limit else {
            return AllowAll.limits(db, subject);
        };
        let storage = Limit {
            kind: "storage".to_owned(),
            used,
            included,
            stop: 110,
            set_by: "this server".to_owned(),
            set_by_code: Some("test.server".to_owned()),
            set_by_values: serde_json::Map::from_iter([(
                "name".to_owned(),
                serde_json::json!("this server"),
            )]),
        };
        async move { Ok(vec![storage]) }.boxed()
    }
    fn preview<'a>(
        &'a self,
        db: &'a DatabaseExecutor<'a>,
        ask: &'a WriteAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Preview>> {
        AllowAll.preview(db, ask)
    }
    #[expect(
        clippy::disallowed_methods,
        reason = "Test policies supply deliberately verbatim refusal text"
    )]
    fn check_store<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        ask: &'a StoreAsk<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        self.checked
            .lock()
            .unwrap()
            .push((ask.store_id, ask.size, ask.caller.clone()));
        if self.refuse_stores {
            return async {
                Ok(Allowance::Refused(Refusal {
                    kind: RefusalKind::Limit,
                    code: "store.limit_reached",
                    sentence: Message::verbatim("The storage limit was reached."),
                    members: Default::default(),
                }))
            }
            .boxed();
        }
        async { Ok(Allowance::Allowed) }.boxed()
    }
    fn settle_store<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        id: Uuid,
        size: Option<u64>,
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        if self.fail_settle {
            return async { anyhow::bail!("settlement unavailable") }.boxed();
        }
        self.settled.lock().unwrap().push((id, size));
        self.origins.lock().unwrap().push((id, origin));
        async move {
            if let Some(table) = self.receipt_table.clone() {
                receipt(tx, table, origin, json!({"store_id": id, "size": size})).await?;
            }
            Ok(())
        }
        .boxed()
    }
    fn free_bytes<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        bytes: &'a [FreedBytes],
        origin: StorageOrigin,
    ) -> BoxFuture<'a, anyhow::Result<()>> {
        self.freed.lock().unwrap().extend_from_slice(bytes);
        self.origins
            .lock()
            .unwrap()
            .extend(bytes.iter().map(|row| (row.id, origin)));
        async move {
            if let Some(table) = self.receipt_table.clone() {
                for row in bytes {
                    receipt(tx, table.clone(), origin, json!({
                        "id": row.id, "bytes": row.bytes, "person_id": row.person_id, "agent_id": row.agent_id
                    })).await?;
                }
            }
            Ok(())
        }.boxed()
    }
}

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        self.0
    }
}

impl BlobStore for LostPart {
    fn capabilities(&self) -> BlobStoreCapabilities {
        self.inner.capabilities()
    }
    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        self.aborts.fetch_add(1, Ordering::SeqCst);
        self.inner.abort(upload)
    }
    fn append_journal<'a>(
        &'a self,
        name: &'a str,
        bytes: BlobBytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.append_journal(name, bytes)
    }
    fn complete<'a>(
        &'a self,
        upload: &'a Upload,
        parts: Vec<Part>,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.complete(upload, parts)
    }
    fn create<'a>(
        &'a self,
        location: &'a str,
        bytes: BlobBytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.create(location, bytes)
    }
    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        async move {
            let upload = self.inner.create_multipart(location).await?;
            if let Some((database, scope)) = &self.erase_on_create {
                erase_on(database, *scope, ErasureCause::Deletion).await?;
            }
            Ok(upload)
        }
        .boxed()
    }
    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.delete(location)
    }
    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        self.inner.list(prefix, cursor)
    }
    fn list_journal<'a>(
        &'a self,
        after: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        self.inner.list_journal(after, cursor)
    }
    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: BlobBytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        async move {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let receipt = self.inner.put_part(upload, number, bytes).await?;
            if self.fail.swap(false, Ordering::SeqCst) {
                return Err(StorageError::Other(anyhow::anyhow!("part response lost")));
            }
            Ok(receipt)
        }
        .boxed()
    }
    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        async move {
            if let Some(gate) = &self.before_read
                && self.calls.fetch_add(1, Ordering::SeqCst) == 0
            {
                gate.hold().await.map_err(StorageError::Other)?;
            }
            self.inner.read(location, range, max_bytes).await
        }
        .boxed()
    }
}

pub fn body(bytes: Vec<u8>) -> ByteStream<'static> {
    stream::once(async move { Ok(bytes.into()) }).boxed()
}
pub async fn bytes(content: AgentFileContent) -> Vec<u8> {
    content
        .bytes
        .try_fold(Vec::new(), |mut all, chunk| async move {
            all.extend_from_slice(&chunk);
            Ok(all)
        })
        .await
        .unwrap()
}
pub fn data(size: usize) -> Vec<u8> {
    (0..size).map(|i| (i % 251) as u8).collect()
}
pub async fn start(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    size: u64,
) -> Result<AgentFileStore, AgentFileError> {
    start_named(store, state, task, "report.bin", size).await
}
pub async fn start_named(
    store: &StoreFixture,
    state: &LibraryState,
    task: &CreatedTask,
    name: &str,
    size: u64,
) -> Result<AgentFileStore, AgentFileError> {
    start_named_as(store, (state, &store.fixture.agent), task, name, size).await
}

pub(super) async fn start_named_as(
    store: &StoreFixture,
    (state, caller): (&LibraryState, &Caller),
    task: &CreatedTask,
    name: &str,
    size: u64,
) -> Result<AgentFileStore, AgentFileError> {
    let mut file = agent_file_input();
    file.file_name = name.to_owned().try_into().unwrap();
    state
        .run_write(async |write| {
            start_agent_file_store(
                write,
                &store.streams,
                caller,
                target(task),
                NewAgentFileStore { file, size },
            )
            .await
        })
        .await
}
pub async fn put(
    store: &StoreFixture,
    _task: &CreatedTask,
    file: &AgentFileStore,
    offset: u64,
    bytes: Vec<u8>,
) -> Result<StoreProgress, AgentFileError> {
    put_as(store, (&store.fixture.agent, SPACE), file, offset, bytes).await
}

pub(super) async fn put_as(
    store: &StoreFixture,
    (caller, space): (&Caller, &str),
    file: &AgentFileStore,
    offset: u64,
    bytes: Vec<u8>,
) -> Result<StoreProgress, AgentFileError> {
    put_agent_file_part(
        &store.fixture.state,
        &store.streams,
        caller,
        StorePart {
            at: FileAt {
                space,
                file: &file.file_id,
            },
            store: &file.id,
            offset,
        },
        body(bytes),
    )
    .await
}
pub async fn report(
    store: &StoreFixture,
    state: &LibraryState,
    _task: &CreatedTask,
    file: &AgentFileStore,
    sent: u64,
) -> Result<AgentFileCompleted, AgentFileError> {
    report_as(store, state, (&store.fixture.agent, SPACE), file, sent).await
}

pub(super) async fn report_as(
    store: &StoreFixture,
    state: &LibraryState,
    (caller, space): (&Caller, &str),
    file: &AgentFileStore,
    sent: u64,
) -> Result<AgentFileCompleted, AgentFileError> {
    report_agent_file(
        state,
        &store.streams,
        caller,
        StoreReport {
            at: Some(FileAt {
                space,
                file: &file.file_id,
            }),
            store: &file.id,
            sent,
        },
    )
    .await
}
pub async fn download(
    store: &StoreFixture,
    file: &AgentFileStore,
    range: Option<ByteRange>,
) -> Result<AgentFileContent, AgentFileError> {
    read_agent_file_content(
        &store.fixture.state,
        &store.streams,
        &store.fixture.person,
        FileContentRead {
            space: &file.space_id,
            key: &file.key,
            range,
            version: None,
        },
    )
    .await
}
pub async fn listing(store: &StoreFixture, prefix: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut cursor = None;
    loop {
        let page = store.blobs.list(prefix, cursor.as_deref()).await.unwrap();
        result.extend(page.objects.into_iter().map(|object| object.location));
        cursor = page.cursor;
        if cursor.is_none() {
            break;
        }
    }
    result.sort();
    result
}
pub fn names_file(event: &Event, file: &AgentFileStore) -> bool {
    let record = event.refs.record.as_ref();
    record.is_some_and(|record| record.id.to_string() == file.file_id)
}

/// Applies the `previews` consumer to the file's upload, as a server's log consumer would.
pub async fn make_render_jobs(store: &StoreFixture, file: &AgentFileStore) {
    make_render_jobs_for(store, file, &[]).await;
}

/// [`make_render_jobs`] on a server whose renderer offers `kinds`.
pub async fn make_render_jobs_for(
    store: &StoreFixture,
    file: &AgentFileStore,
    kinds: &[PreviewKind],
) {
    let database = &store.fixture.database;
    let uploaded = |event: &Event| event.kind == FILE_UPLOADED.name && names_file(event, file);
    // Postgres shows an event only once every older transaction has ended.
    let event = wait_for_events(database, 1, uploaded)
        .await
        .unwrap()
        .into_iter()
        .find(uploaded)
        .unwrap();
    let largest = FileSettings::default().largest_preview;
    let consumers = consumers(kinds, largest);
    let previews = consumers
        .iter()
        .find(|consumer| consumer.name() == "previews")
        .unwrap();
    let tx = database.begin().await.unwrap();
    previews
        .after_commit()
        .unwrap()
        .apply(&tx, &event, &Parts::default(), None)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

pub fn registry() -> ErasureRegistry {
    store_registry(
        Arc::new(AllowAll),
        EventLog::new(vec![], EventWake::default()),
    )
}

pub fn store_registry(entitlements: Arc<dyn Entitlements>, events: EventLog) -> ErasureRegistry {
    ErasureRegistry::new(
        [
            purge_functions(),
            comment_purge_functions(),
            file_purge_functions(entitlements, events, &lorebay_core::Settings::default()),
            render_job_purge_functions(),
        ]
        .concat(),
        [file_location_owners(), render_job_location_owners()].concat(),
    )
    .unwrap()
}

const RECEIPTS: &str = "test_storage_receipts";

pub async fn create_receipts(db: &DatabaseConnection) {
    let tx = db.begin().await.unwrap();
    tx.execute(
        &Table::create()
            .table(Alias::new(RECEIPTS))
            .col(ColumnDef::new(Alias::new("id")).uuid().primary_key())
            .col(
                ColumnDef::new(Alias::new("receipt"))
                    .json_binary()
                    .not_null(),
            )
            .to_owned(),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

pub async fn storage_receipts(db: &DatabaseConnection) -> Vec<Value> {
    db.query_all(
        &Query::select()
            .column(Alias::new("receipt"))
            .from(Alias::new(RECEIPTS))
            .to_owned(),
    )
    .await
    .unwrap()
    .iter()
    .map(|row| row.try_get_by_index(0).unwrap())
    .collect()
}

async fn receipt(
    tx: &DatabaseTransaction,
    table: Alias,
    origin: StorageOrigin,
    effect: Value,
) -> anyhow::Result<()> {
    tx.execute(
        &Query::insert()
            .into_table(table)
            .columns([Alias::new("id"), Alias::new("receipt")])
            .values([
                Expr::val(Uuid::now_v7()),
                Expr::val(json!({"origin": format!("{origin:?}"), "effect": effect})),
            ])?
            .to_owned(),
    )
    .await?;
    Ok(())
}
pub async fn erase_scope(store: &StoreFixture, scope: Scope) {
    erase_with_cause(store, scope, ErasureCause::Deletion).await;
}

pub async fn erase_with_cause(store: &StoreFixture, scope: Scope, cause: ErasureCause) {
    erase_on(&store.fixture.database, scope, cause)
        .await
        .unwrap();
}

pub fn live(body: FileDetailBody) -> Box<AgentFileDetail> {
    let detail = match body {
        FileDetailBody::Live(detail) => Some(detail),
        FileDetailBody::Erased(_) => None,
    };
    detail.unwrap()
}

pub async fn blob_streams(
    runtime: &Database,
    kind: &str,
) -> (FileStreams, Directory, Option<TestObjectStore>) {
    let directory = Directory::new();
    let service = if kind == "s3" {
        Some(object_store().await.unwrap())
    } else {
        None
    };
    let mut config = Config::builder().path(directory.0.join("blobs")).build();
    if let Some(service) = &service {
        config.blob_store = BlobStoreKind::S3;
        config.s3 = S3Config::builder()
            .bucket(service.bucket().to_owned())
            .endpoint(service.endpoint().to_owned())
            .region(service.region().to_owned())
            .access_key_id(service.access_key_id().to_owned())
            .secret_access_key(service.secret_access_key().to_owned())
            .build();
    }
    let blobs = default_blob_store(&config, &StorageSettings::default())
        .await
        .unwrap();
    let keys = ScopeKeys::new(
        runtime.clone(),
        Arc::new(LocalKeyFile::new(Some(directory.0.join("keys")))),
        Arc::new(SystemClock),
        &StorageSettings::default(),
    );
    let streams = FileStreams::new(blobs.clone(), keys, Root::new("lorebay").unwrap());
    (streams, directory, service)
}
// The stream's item type keeps the BlobStore wrapper on the existing public port.
type BlobBytes = <ByteStream<'static> as TryStream>::Ok;

async fn erase_on(
    database: &DatabaseConnection,
    scope: Scope,
    cause: ErasureCause,
) -> Result<(), StorageError> {
    let tx = database.begin().await.map_err(anyhow::Error::from)?;
    erase(
        &tx,
        &registry(),
        &[Erasure {
            scope,
            tenant_id: Some(TENANT_ID.parse().unwrap()),
            space_id: None,
            cause,
            class: PurgeClass::Hour,
        }],
        &ErasureParts::new(),
    )
    .await?;
    tx.commit().await.map_err(anyhow::Error::from)?;
    Ok(())
}
