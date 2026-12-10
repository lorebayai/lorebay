use std::collections::HashMap;
use std::env;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use http::{Extensions, HeaderMap};
use lorebay_core::{
    AgentFileCompleted, AgentFileError, AgentFileRegistered, AgentFileRegistration, AllowAll,
    Caller, CallerPolicy, CallerResolver, CheckpointAdded, CreatedTask, DatabaseTransactions,
    DownloadRequest, DownloadSpec, Entitlements, FileStorage, LibraryInterfaces, LibrarySettings,
    LibraryState, NewAgentFile, NewSpace, NewTenant, OperationWriteRecord, PageOptions,
    PersonDetails, RecordRef, Refs, Space, SpaceError, SpaceReference, TaskFilters, TaskInclude,
    TaskRead, TaskTarget, TaskTitle, Tenant, TenantDetails, TenantError, TenantKind, UploadRequest,
    UploadSpec, Write, WriteRecord, WriteScope, add_checkpoint, add_person, complete_agent_file,
    create_space, create_task, create_tenant, delete_agent_file, prepare_agent_file_completion,
    read_task, register_agent_file,
};
use lorebay_database::{Database as RuntimeDatabase, DatabaseOptions};
use lorebay_storage::{ErasureRegistry, purge_functions};
use lorebay_testkit::database::{postgres, sqlite};
use lorebay_types::Secret;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, JoinType, Query};
use sea_orm::{
    ConnectOptions, ConnectionTrait, Database, DatabaseConnection, DatabaseTransaction,
    IsolationLevel, Order, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use sea_orm_migration::{MigrationTrait, MigratorTrait, SchemaManager, async_trait};
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio::task::{JoinHandle, yield_now};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::agent_file_stores::support::{StoreFixture, blob_streams};

mod sqlite_busy;

pub use sqlite_busy::*;

pub const PERSON_ID: &str = "019b0200-0000-7000-8000-000000000011";
pub const TENANT_ID: &str = "019b0200-0000-7000-8000-000000000012";
pub const FIRST_TENANT_ID: &str = "019b0200-0000-7000-8000-000000000013";
pub const SECOND_TENANT_ID: &str = "019b0200-0000-7000-8000-000000000014";
pub const OTHER_TENANT_ID: &str = "019b0200-0000-7000-8000-000000000015";

pub const TIMEOUT: Duration = Duration::from_secs(20);
pub const SPACE: &str = "team";
pub const POSTGRES_CONNECTIONS: usize = 6;

pub struct Fixture {
    pub database: DatabaseConnection,
    pub state: LibraryState,
    pub storage: Arc<Files>,
    pub registry: ErasureRegistry,
    pub agent: Caller,
    pub person: Caller,
}

impl Fixture {
    pub async fn space(&self) {
        self.state
            .run_write(async |write| {
                create_space(
                    write,
                    &self.person,
                    NewSpace::new("Team".to_owned(), "Shared work".to_owned(), None).unwrap(),
                )
                .await
            })
            .await
            .unwrap();
    }

    pub async fn task(&self, title: &str) -> CreatedTask {
        new_task(&self.state, &self.agent, title).await
    }

    pub async fn read(&self, task: &CreatedTask) -> TaskRead {
        self.read_in_space(SPACE, task).await
    }

    pub async fn read_in_space(&self, space: &str, task: &CreatedTask) -> TaskRead {
        read_task(
            &self.state,
            &self.person,
            space,
            &task.key,
            Some(TaskInclude::Outline(page())),
        )
        .await
        .unwrap()
    }

    pub fn state_with(&self, gates: Gates) -> LibraryState {
        state(self.database.clone(), self.storage.clone(), gates)
    }

    pub fn recording_state(&self, records: &Records) -> LibraryState {
        self.state_with(Gates {
            records: Some(records.clone()),
            ..Gates::default()
        })
    }

    pub fn state_on(&self, database: &DatabaseConnection, gates: Gates) -> LibraryState {
        state(database.clone(), self.storage.clone(), gates)
    }

    pub fn state_reporting_pid(&self) -> (LibraryState, mpsc::UnboundedReceiver<i32>) {
        let (report_pid, pid) = mpsc::unbounded_channel();
        let state = self.state_with(Gates {
            report_pid: Some(report_pid),
            ..Gates::default()
        });
        (state, pid)
    }

    pub async fn wait_for_person_lock(&self, pid: i32) {
        self.wait_for_tenant_lock(pid, "FOR NO KEY UPDATE").await;
    }

    pub async fn wait_for_tenant_lock(&self, pid: i32, mode: &str) {
        self.wait_for_lock(pid).await;
        let tables = [
            "space",
            "space_task",
            "space_person",
            "member",
            "space_agent_file",
        ];
        let child_tables = Query::select()
            .column(Alias::new("oid"))
            .from(Alias::new("pg_class"))
            .and_where(Expr::col(Alias::new("relname")).is_in(tables))
            .to_owned();
        let modes = ["RowShareLock", "RowExclusiveLock"];
        let child_locks = Query::select()
            .column(Alias::new("relation"))
            .from(Alias::new("pg_locks"))
            .and_where(Expr::col(Alias::new("pid")).eq(pid))
            .and_where(Expr::col(Alias::new("granted")).eq(true))
            .and_where(Expr::col(Alias::new("mode")).is_in(modes))
            .and_where(Expr::col(Alias::new("relation")).in_subquery(child_tables))
            .to_owned();
        let row = self
            .database
            .query_one(
                Query::select()
                    .column(Alias::new("query"))
                    .expr(Expr::exists(child_locks))
                    .from(Alias::new("pg_stat_activity"))
                    .and_where(Expr::col(Alias::new("pid")).eq(pid)),
            )
            .await
            .unwrap()
            .unwrap();
        let query: String = row.try_get_by_index(0).unwrap();
        assert!(query.contains("space_tenant"), "{query}");
        assert!(query.contains(mode), "{query}");
        assert!(
            !row.try_get_by_index::<bool>(1).unwrap(),
            "child lock precedes tenant wait"
        );
    }

    pub async fn wait_for_slug_lock(&self, pid: i32, slug: &str) {
        let hash = self
            .database
            .query_one(
                Query::select().expr(
                    Func::cust(Alias::new("hashtextextended"))
                        .args([Expr::val(slug), Expr::val(0_i64)]),
                ),
            )
            .await
            .unwrap()
            .unwrap()
            .try_get_by_index::<i64>(0)
            .unwrap();
        let [a, b, c, d, e, f, g, h] = hash.to_be_bytes();
        let class = i64::from(u32::from_be_bytes([a, b, c, d]));
        let object = i64::from(u32::from_be_bytes([e, f, g, h]));
        timeout(TIMEOUT, async {
            loop {
                let mut query = Query::select();
                query.columns([Alias::new("locktype"), Alias::new("mode")]);
                for column in ["classid", "objid", "objsubid"] {
                    query.expr(Expr::col(Alias::new(column)).cast_as(Alias::new("bigint")));
                }
                let row = self
                    .database
                    .query_one(
                        query
                            .from(Alias::new("pg_locks"))
                            .and_where(Expr::col(Alias::new("pid")).eq(pid))
                            .and_where(Expr::col(Alias::new("granted")).eq(false)),
                    )
                    .await
                    .unwrap();
                if let Some(row) = row {
                    assert_eq!(
                        row.try_get_by_index::<String>(0).unwrap(),
                        "advisory",
                        "expected the slug advisory lock for {slug}"
                    );
                    assert_eq!(row.try_get_by_index::<String>(1).unwrap(), "ExclusiveLock");
                    assert_eq!(row.try_get_by_index::<Option<i64>>(2).unwrap(), Some(class));
                    assert_eq!(
                        row.try_get_by_index::<Option<i64>>(3).unwrap(),
                        Some(object)
                    );
                    assert_eq!(row.try_get_by_index::<Option<i64>>(4).unwrap(), Some(1));
                    break;
                }
                yield_now().await;
            }
        })
        .await
        .expect("expected the competing claim to wait for its slug advisory lock");
    }

    pub async fn wait_for_lock(&self, pid: i32) {
        timeout(TIMEOUT, async {
            loop {
                let row = self
                    .database
                    .query_one(
                        Query::select()
                            .expr(Expr::value(1))
                            .from(Alias::new("pg_locks"))
                            .and_where(Expr::col(Alias::new("pid")).eq(pid))
                            .and_where(Expr::col(Alias::new("granted")).eq(false)),
                    )
                    .await
                    .unwrap();
                if row.is_some() {
                    break;
                }
                yield_now().await;
            }
        })
        .await
        .expect("expected the second transaction to wait for a PostgreSQL lock");
    }
}

// Each fixture can open seven connections against a shared 100-connection service.
static DATABASE_SLOTS: Semaphore = Semaphore::const_new(4);

pub async fn with_postgres(run: impl AsyncFnOnce(&Fixture)) {
    let _database_slot = DATABASE_SLOTS.acquire().await.unwrap();
    let test_database = postgres().await.unwrap_or_else(|error| panic!("{error:#}"));
    let test = AssertUnwindSafe(async {
        let database = connect(
            &test_database.url(),
            POSTGRES_CONNECTIONS.try_into().unwrap(),
        )
        .await
        .unwrap();
        let result = AssertUnwindSafe(async {
            Migrator::up(&database, None).await.unwrap();
            let fixture = fixture(database.clone());
            initialize_tenant(&fixture).await;
            run(&fixture).await;
        })
        .catch_unwind()
        .await;
        let closed = database.close().await;
        if let Err(cause) = result {
            resume_unwind(cause);
        }
        closed.unwrap();
    })
    .catch_unwind()
    .await;

    let removed = test_database.remove().await;
    if let Err(cause) = test {
        if let Err(error) = removed {
            eprintln!("{error:#}");
        }
        resume_unwind(cause);
    }
    removed.unwrap();
}

pub async fn with_sqlite(run: impl AsyncFnOnce(&Fixture, &Fixture)) {
    let file = sqlite().unwrap();
    let mut options = ConnectOptions::new(format!("sqlite://{}?mode=rwc", file.path().display()));
    options
        .max_connections(1)
        .map_sqlx_sqlite_opts(|options| options.foreign_keys(true).busy_timeout(TIMEOUT));
    let database = Database::connect(options.clone()).await.unwrap();
    let other = Database::connect(options).await.unwrap();
    Migrator::up(&database, None).await.unwrap();
    let result = AssertUnwindSafe(async {
        let fixture = fixture(database.clone());
        initialize_tenant(&fixture).await;
        run(&fixture, &self::fixture(other.clone())).await;
    })
    .catch_unwind()
    .await;
    let closed = database.close().await;
    let other_closed = other.close().await;
    if let Err(cause) = result {
        resume_unwind(cause);
    }
    closed.unwrap();
    other_closed.unwrap();
}

pub async fn new_space(
    write: &mut Write<'_>,
    caller: &Caller,
    slug: &str,
) -> Result<(Space, SpaceReference), SpaceError> {
    create_space(
        write,
        caller,
        NewSpace::new(
            "Team".to_owned(),
            "Shared work".to_owned(),
            Some(slug.to_owned()),
        )
        .unwrap(),
    )
    .await
}

pub fn spawn_tenant(
    state: LibraryState,
    caller: Caller,
) -> JoinHandle<Result<Tenant, TenantError>> {
    tokio::spawn(async move {
        let input =
            TenantDetails::new("Acme".to_owned(), "acme".to_owned().try_into().unwrap()).unwrap();
        let input = NewTenant::builder()
            .id(caller.tenant_id.clone())
            .details(input)
            .creator_person_id(caller.person_id.clone())
            .build();
        state
            .run_write(async |write| create_tenant(write, Some(&caller), input).await)
            .await
    })
}

async fn initialize_tenant(fixture: &Fixture) {
    let transaction = fixture
        .database
        .begin_with_options(TransactionOptions {
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
            ..Default::default()
        })
        .await
        .unwrap();
    let input =
        TenantDetails::new("Team".to_owned(), "team".to_owned().try_into().unwrap()).unwrap();
    fixture
        .state
        .run_write_in_transaction(&transaction, async |write| {
            create_tenant(
                write,
                Some(&fixture.person),
                NewTenant::builder()
                    .id(fixture.person.tenant_id.clone())
                    .details(input)
                    .creator_person_id(fixture.person.person_id.clone())
                    .build(),
            )
            .await?;
            add_person(
                write,
                &fixture.person.tenant_id,
                TenantKind::Org,
                &fixture.person.person_id,
                PersonDetails::new("alice".to_owned(), "alice".to_owned())?,
            )
            .await?;
            Ok::<_, anyhow::Error>(())
        })
        .await
        .unwrap();
    transaction.commit().await.unwrap();
}

#[derive(Default)]
pub struct Gates {
    pub empty_commit_delay: Option<Duration>,
    pub begin_started: Option<Arc<Notify>>,
    pub begin_finished: Option<Arc<Notify>>,
    pub before_begin: Option<Arc<Gate>>,
    pub commit_error: Option<&'static str>,
    pub before_commit: Option<Arc<Gate>>,
    pub before_commit_number: Option<(usize, Arc<Gate>)>,
    pub report_pid: Option<mpsc::UnboundedSender<i32>>,
    pub records: Option<Records>,
    pub caller_policy: Option<Arc<dyn CallerPolicy>>,
    pub entitlements: Option<Arc<dyn Entitlements>>,
}

#[derive(Default)]
pub struct Pause(Arc<Gate>);

impl Pause {
    pub fn gate(&self) -> Arc<Gate> {
        Arc::clone(&self.0)
    }

    pub async fn reached(&self) {
        timeout(TIMEOUT, self.0.reached.notified())
            .await
            .expect("transaction did not reach the gate");
    }

    pub fn release(&self) {
        self.0.release.notify_one();
    }
}

impl Drop for Pause {
    fn drop(&mut self) {
        self.release();
    }
}

#[derive(Default)]
pub struct Gate {
    reached: Notify,
    release: Notify,
}

impl Gate {
    async fn hold(&self) -> Result<()> {
        self.reached.notify_one();
        timeout(TIMEOUT * 2, self.release.notified())
            .await
            .context("transaction gate timed out")
    }
}

pub type Records = Arc<Mutex<Vec<Vec<OperationWriteRecord>>>>;

#[derive(Default)]
pub struct Files {
    files: Mutex<HashMap<String, Vec<u8>>>,
    delete_gate: Mutex<Option<Arc<Gate>>>,
    fail_delete: AtomicBool,
    deletes: AtomicUsize,
}

impl Files {
    pub fn pause_delete(&self, gate: Arc<Gate>) {
        *self.delete_gate.lock().unwrap() = Some(gate);
    }

    pub fn fail_next_delete(&self) {
        self.fail_delete.store(true, Ordering::Relaxed);
    }

    pub fn deletes(&self) -> usize {
        self.deletes.load(Ordering::Relaxed)
    }

    pub fn upload(&self, registration: &AgentFileRegistered, bytes: &[u8]) -> String {
        let location = registration.upload.url.expose().clone();
        let old = self
            .files
            .lock()
            .unwrap()
            .insert(location.clone(), bytes.to_vec());
        assert!(old.is_none());
        location
    }

    pub fn contains(&self, location: &str, bytes: &[u8]) -> bool {
        self.files
            .lock()
            .unwrap()
            .get(location)
            .is_some_and(|stored| stored == bytes)
    }
}

impl FileStorage for Files {
    fn upload_url<'a>(&'a self, request: UploadSpec<'a>) -> BoxFuture<'a, Result<UploadRequest>> {
        Box::pin(async move {
            Ok(UploadRequest {
                method: "PUT".to_owned(),
                url: Secret::from(request.location.to_owned()),
                headers: [("If-None-Match".to_owned(), "*".to_owned())].into(),
                expires_at: 0,
            })
        })
    }

    fn download_url<'a>(
        &'a self,
        request: DownloadSpec<'a>,
    ) -> BoxFuture<'a, Result<DownloadRequest>> {
        Box::pin(async move {
            Ok(DownloadRequest {
                url: Secret::from(request.location.to_owned()),
                expires_at: 0,
            })
        })
    }

    fn size<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<Option<u64>>> {
        Box::pin(async move {
            Ok(self
                .files
                .lock()
                .unwrap()
                .get(location)
                .map(|bytes| bytes.len() as u64))
        })
    }

    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.deletes.fetch_add(1, Ordering::Relaxed);
            let gate = self.delete_gate.lock().unwrap().take();
            if let Some(gate) = gate {
                gate.hold().await?;
            }
            anyhow::ensure!(
                !self.fail_delete.swap(false, Ordering::Relaxed),
                "storage deletion failed"
            );
            self.files.lock().unwrap().remove(location);
            Ok(())
        })
    }
}

struct NoIdentity;

impl CallerResolver for NoIdentity {
    fn resolve<'a>(
        &'a self,
        _headers: &'a HeaderMap,
        _extensions: &'a Extensions,
    ) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }
}

struct Transactions {
    database: DatabaseConnection,
    gates: Gates,
    commits: AtomicUsize,
}

impl DatabaseTransactions for Transactions {
    fn begin_read(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async {
            Ok(self
                .database
                .begin_with_options(TransactionOptions {
                    isolation_level: Some(IsolationLevel::RepeatableRead),
                    ..Default::default()
                })
                .await?)
        })
    }

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.commit().await?) })
    }

    fn begin_write(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async {
            if let Some(gate) = &self.gates.before_begin {
                gate.hold().await?;
            }
            if let Some(started) = &self.gates.begin_started {
                started.notify_one();
            }
            let transaction = self
                .database
                .begin_with_options(TransactionOptions {
                    sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
                    ..Default::default()
                })
                .await?;
            if let Some(finished) = &self.gates.begin_finished {
                finished.notify_one();
            }
            if let Some(report) = &self.gates.report_pid {
                let row = transaction
                    .query_one(Query::select().expr(Func::cust(Alias::new("pg_backend_pid"))))
                    .await?
                    .context("no PostgreSQL backend PID")?;
                report.send(row.try_get_by_index(0)?)?;
            }
            Ok(transaction)
        })
    }

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        records: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if records.is_empty()
                && let Some(delay) = self.gates.empty_commit_delay
            {
                sleep(delay).await;
            }
            if let Some(gate) = &self.gates.before_commit {
                gate.hold().await?;
            }
            let number = self.commits.fetch_add(1, Ordering::Relaxed) + 1;
            if let Some((expected, gate)) = &self.gates.before_commit_number
                && number == *expected
            {
                gate.hold().await?;
            }
            if let Some(error) = self.gates.commit_error {
                transaction.rollback().await?;
                anyhow::bail!(error);
            }
            transaction.commit().await?;
            if let Some(observed) = &self.gates.records {
                observed.lock().unwrap().push(
                    records
                        .iter()
                        .map(|record| OperationWriteRecord {
                            operation: record.operation,
                            caller: record.caller.cloned(),
                            scope: record.scope.clone(),
                            space_id: record.space_id.clone(),
                            refs: record.refs.to_vec(),
                        })
                        .collect(),
                );
            }
            Ok(())
        })
    }

    fn abandon_write(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.rollback().await?) })
    }
}

pub async fn new_task(state: &LibraryState, caller: &Caller, title: &str) -> CreatedTask {
    let title = title.to_owned().try_into().unwrap();
    state
        .run_write(async |write| create_task(write, caller, SPACE, title).await)
        .await
        .unwrap()
}

pub async fn register(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
) -> AgentFileRegistered {
    state
        .run_write(async |write| {
            register_agent_file(
                write,
                caller,
                target(task),
                NewAgentFile {
                    file_name: "report.txt".to_owned().try_into().unwrap(),
                    summary: "Result".to_owned().try_into().unwrap(),
                },
            )
            .await
        })
        .await
        .unwrap()
        .issue_upload(state)
        .await
        .unwrap()
}

pub async fn finish_registration(
    fixture: &Fixture,
    task: &CreatedTask,
    registration: AgentFileRegistration,
) -> AgentFileRegistered {
    let file = registration.issue_upload(&fixture.state).await.unwrap();
    fixture.storage.upload(&file, b"result");
    complete(&fixture.state, &fixture.agent, target(task), &file.key)
        .await
        .unwrap();
    file
}

pub async fn complete(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    key: &str,
) -> Result<AgentFileCompleted, AgentFileError> {
    let prepared = prepare_agent_file_completion(state, caller, target, key).await?;
    state
        .run_write(async |write| complete_agent_file(write, caller, target, prepared).await)
        .await?
        .into_result()
}

pub fn spawn_completion(
    state: LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    key: &str,
) -> JoinHandle<Result<AgentFileCompleted, AgentFileError>> {
    let caller = caller.clone();
    let task = task.clone();
    let key = key.to_owned();
    tokio::spawn(async move { complete(&state, &caller, target(&task), &key).await })
}

pub fn agent_file_input() -> NewAgentFile {
    NewAgentFile {
        file_name: "report.txt".to_owned().try_into().unwrap(),
        summary: "Result".to_owned().try_into().unwrap(),
    }
}

pub async fn delete(
    state: &LibraryState,
    caller: &Caller,
    target: TaskTarget<'_>,
    key: &str,
) -> Result<(), AgentFileError> {
    state
        .run_write(async |write| delete_agent_file(write, caller, target, key).await)
        .await
}

pub fn target(task: &CreatedTask) -> TaskTarget<'_> {
    TaskTarget {
        path_space: None,
        task_id: task.task_id.expose(),
    }
}

pub fn page() -> PageOptions {
    PageOptions {
        page_size: 100,
        cursor: None,
    }
}

pub async fn next_pid(receiver: &mut mpsc::UnboundedReceiver<i32>) -> i32 {
    timeout(TIMEOUT, receiver.recv())
        .await
        .expect("backend PID timed out")
        .expect("backend PID unavailable")
}

pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
        .try_into()
        .unwrap()
}

pub async fn append(
    state: &LibraryState,
    caller: &Caller,
    task: &CreatedTask,
    content: &str,
) -> CheckpointAdded {
    let content = content.to_owned().try_into().unwrap();
    state
        .run_write(async |write| add_checkpoint(write, caller, target(task), content).await)
        .await
        .unwrap()
}

pub fn filters(keyword: Option<&str>) -> TaskFilters {
    TaskFilters {
        person: None,
        agent: None,
        state: None,
        own_open: false,
        claimable: false,
        keyword: keyword.map(|value| value.to_owned().try_into().unwrap()),
    }
}

pub async fn wait_until_after(then: i64) {
    timeout(TIMEOUT, async {
        while now_millis() <= then {
            yield_now().await;
        }
    })
    .await
    .expect("clock did not advance before the timeout");
}

pub fn title(value: &str) -> TaskTitle {
    value.to_owned().try_into().unwrap()
}

pub async fn backend_pid(transaction: &DatabaseTransaction) -> i32 {
    transaction
        .query_one(Query::select().expr(Func::cust(Alias::new("pg_backend_pid"))))
        .await
        .unwrap()
        .unwrap()
        .try_get_by_index(0)
        .unwrap()
}

async fn connect(url: &str, connections: u32) -> Result<DatabaseConnection> {
    let mut options = ConnectOptions::new(url);
    options
        .max_connections(connections)
        .connect_timeout(Duration::from_secs(3));
    Ok(Database::connect(options).await?)
}

fn fixture(database: DatabaseConnection) -> Fixture {
    let storage = Arc::new(Files::default());
    let person = Caller {
        person_id: PERSON_ID.to_owned(),
        agent_name: None,
        tenant_id: TENANT_ID.to_owned(),
        tenant_kind: TenantKind::Org,
    };
    let agent = Caller {
        agent_name: Some("research".to_owned()),
        ..person.clone()
    };
    let state = state(database.clone(), storage.clone(), Gates::default());
    Fixture {
        database,
        state,
        storage,
        registry: ErasureRegistry::new(purge_functions(), Vec::new()).unwrap(),
        agent,
        person,
    }
}

fn state(database: DatabaseConnection, storage: Arc<Files>, mut gates: Gates) -> LibraryState {
    let lifetime = Duration::from_secs(30);
    let caller_policy = gates
        .caller_policy
        .take()
        .unwrap_or_else(|| Arc::new(AllowAll));
    let entitlements = gates
        .entitlements
        .take()
        .unwrap_or_else(|| Arc::new(AllowAll));
    let interfaces = LibraryInterfaces::builder()
        .caller(Arc::new(NoIdentity))
        .caller_policy(caller_policy)
        .database(Arc::new(Transactions {
            database,
            gates,
            commits: AtomicUsize::new(0),
        }))
        .entitlements(entitlements)
        .storage(storage)
        .build();
    LibraryState::new(
        LibrarySettings::builder()
            .public_url("http://localhost".to_owned())
            .mcp_path("/mcp".to_owned())
            .server_name("test".to_owned())
            .server_version("0".to_owned())
            .authorization_server("http://localhost".to_owned())
            .upload_size_limit(100_u64)
            .upload_url_lifetime(lifetime)
            .download_url_lifetime(lifetime)
            .inline_content_types(Vec::new())
            .build(),
        interfaces,
    )
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut list: Vec<_> = [lorebay_core::migrations(), lorebay_storage::migrations()]
            .into_iter()
            .flatten()
            .collect();
        list.sort_by(|left, right| left.name().cmp(right.name()));
        list
    }
}

pub fn assert_record_refs(records: &Records, tenant: &str, kind: &str) {
    let committed = records.lock().unwrap();
    let record = &committed[0][0];
    assert_eq!(record.scope, WriteScope::Tenant(tenant.to_owned()));
    assert_eq!(record.refs[0].record.as_ref().unwrap().kind, kind);
    assert!(record.refs[0].space_id.is_some());
}

pub async fn known_file_refs(fixture: &Fixture) -> Vec<(String, Refs)> {
    let file = Alias::new("space_agent_file");
    let space = Alias::new("space");
    let rows = fixture
        .database
        .query_all(
            Query::select()
                .columns(
                    ["id", "space_id", "task_id"].map(|column| (file.clone(), Alias::new(column))),
                )
                .column((space.clone(), Alias::new("tenant_id")))
                .from(file.clone())
                .join(
                    JoinType::InnerJoin,
                    space.clone(),
                    Expr::col((file.clone(), Alias::new("space_id")))
                        .equals((space, Alias::new("id"))),
                )
                .order_by((file, Alias::new("number")), Order::Asc),
        )
        .await
        .unwrap();
    rows.into_iter()
        .map(|row| {
            let id = row.try_get_by_index::<Uuid>(0).unwrap();
            let space = row.try_get_by_index::<Uuid>(1).unwrap();
            let task = row.try_get_by_index::<Uuid>(2).unwrap();
            let tenant = row.try_get_by_index::<Uuid>(3).unwrap();
            (
                tenant.to_string(),
                Refs::builder()
                    .space_id(Some(space))
                    .record(Some(RecordRef::builder().kind("file").id(id).build()))
                    .outermost(Some(RecordRef::builder().kind("task").id(task).build()))
                    .build(),
            )
        })
        .collect()
}

#[expect(
    clippy::disallowed_methods,
    reason = "SeaQuery has no SQLite busy_timeout pragma builder"
)]
pub async fn sqlite_no_wait(connection: &DatabaseConnection) -> Result<()> {
    connection
        .execute_unprepared("PRAGMA busy_timeout = 0")
        .await?;
    Ok(())
}

pub async fn with_blob_stores(run: impl AsyncFn(&StoreFixture)) {
    for backend in ["sqlite", "postgres"] {
        if env::var("LOREBAY_TEST_DATABASE").is_ok_and(|selected| selected != backend) {
            continue;
        }
        for kind in ["local", "s3"] {
            if env::var("LOREBAY_TEST_BLOB_STORE").is_ok_and(|selected| selected != kind) {
                continue;
            }
            with_blob_store(backend, kind, &run).await;
        }
    }
}

async fn with_blob_store(backend: &str, kind: &str, run: &impl AsyncFn(&StoreFixture)) {
    let _slot = DATABASE_SLOTS.acquire().await.unwrap();
    let postgres = if backend == "postgres" {
        Some(postgres().await.unwrap())
    } else {
        None
    };
    let sqlite = if backend == "sqlite" {
        Some(sqlite().unwrap())
    } else {
        None
    };
    let url = postgres.as_ref().map_or_else(
        || {
            format!(
                "sqlite://{}?mode=rwc",
                sqlite.as_ref().unwrap().path().display()
            )
        },
        |db| db.url(),
    );
    let connection = connect(
        &url,
        if backend == "sqlite" {
            1
        } else {
            POSTGRES_CONNECTIONS.try_into().unwrap()
        },
    )
    .await
    .unwrap();
    Migrator::up(&connection, None).await.unwrap();
    let manager = SchemaManager::new(&connection);
    for migration in lorebay_jobs::migrations() {
        migration.up(&manager).await.unwrap();
    }
    let fixture = fixture(connection.clone());
    initialize_tenant(&fixture).await;
    let runtime = RuntimeDatabase::connect(&DatabaseOptions::from_url(url.into()).unwrap())
        .await
        .unwrap();
    let (streams, _directory, _service) = blob_streams(&runtime, kind).await;
    let blobs = streams.blobs.clone();
    let store = StoreFixture {
        fixture,
        runtime,
        blobs,
        streams,
    };
    let result = AssertUnwindSafe(run(&store)).catch_unwind().await;
    store.runtime.connection().clone().close().await.unwrap();
    connection.close().await.unwrap();
    if let Some(postgres) = postgres {
        postgres.remove().await.unwrap();
    }
    if let Err(cause) = result {
        resume_unwind(cause);
    }
}
