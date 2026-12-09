use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::future::pending;
use std::mem::take;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::HeaderMap;
use chrono::{DateTime, FixedOffset};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AuthState, Config, Identity, OrgTenant, UsersFileAccountMap, UsersFileAccounts,
    default_account_store, default_consent_pages, hash_password, jobs, state as auth_state,
};
use lorebay_core::{
    Caller, CallerResolver, DatabaseTransactions, DownloadRequest, DownloadSpec, FilePage,
    FileStorage, LibraryInterfaces, LibrarySettings, LibraryState, Membership, MembershipPage,
    NewTenant, OperationHandle, OperationWriteRecord, Person, SpaceRole, SpaceRoles,
    StoredFilePage, Tenant, TenantDetails, TenantKind, TenantSlug, UploadRequest, UploadSpec,
    WriteOperation, WriteRecord, WriteScope, create_tenant, delete_tenant, people_in_tenant,
    resolve_tenant_slug,
};
use lorebay_database::{Database, DatabaseOptions, HostMigrations, begin_read, migrate};
use lorebay_http::default_rate_limit_store;
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, PostgresLeases, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_testkit::database::{postgres, sqlite};
use lorebay_types::{Bases, Clock, Parts, Secret, SystemClock};
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Func, LockBehavior, LockType, Query};
use sea_orm::{
    AccessMode, ConnectOptions, ConnectionTrait, Database as SeaOrmDatabase, DatabaseConnection,
    DatabaseTransaction, DbBackend, DbErr, IsolationLevel, RuntimeErr, SqliteTransactionMode,
    TransactionOptions, TransactionTrait,
};
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use tempfile::TempDir;
use tokio::sync::{Notify, oneshot};
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};
use typed_builder::TypedBuilder;
use url::Url;
use uuid::{NoContext, Timestamp, Uuid};

pub(super) type Records = Arc<Mutex<Vec<Vec<OperationWriteRecord>>>>;

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct AuthHarness {
    dir: Arc<TempDir>,
    pub state: AuthState,
    pub parts: Arc<Parts>,
    pub records: Records,
    pub hold: Arc<CommitHold>,
    pub map: Arc<InMemoryAccountMap>,
    files_written: Arc<AtomicUsize>,
}

// Stateful one-shot commit gate shared via Arc; Clone/TypedBuilder would split synchronization state.
#[derive(Debug, Default)]
pub(super) struct CommitHold {
    target: AtomicUsize,
    count: AtomicUsize,
    entered: Notify,
    aborted: Mutex<Option<oneshot::Sender<()>>>,
}

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct InMemoryAccountMap {
    #[builder(default = Arc::default())]
    entries: Arc<Mutex<BTreeMap<String, Uuid>>>,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct TestDatabase {
    pub database: Database,
    #[builder(default = None)]
    pub observer: Option<DatabaseConnection>,
    leases: Arc<dyn JobLeases>,
}

impl AuthHarness {
    pub fn new(db: &TestDatabase) -> Result<Self> {
        let dir = Arc::new(tempfile::tempdir()?);
        let records = Records::default();
        let hold = Arc::new(CommitHold::default());
        let map = Arc::new(InMemoryAccountMap::default());
        let library = build_library_state(db.database.clone(), records.clone(), hold.clone())?;
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .build();
        let org_tenant = OrgTenant::default();
        let bases = Bases::builder()
            .web(Url::parse("http://127.0.0.1:8080/")?)
            .api(Url::parse("http://127.0.0.1:8080/api/")?)
            .mcp(Url::parse("http://127.0.0.1:8080/mcp/")?)
            .previews(None)
            .build();
        let mut parts = Parts::default();
        parts.insert(config.clone());
        parts.insert(org_tenant.clone());
        parts.insert(db.database.clone());
        parts.insert(library);
        parts.insert(default_consent_pages());
        parts.insert(Arc::new(SystemClock) as Arc<dyn Clock>);
        parts.insert(bases);
        parts.insert(default_account_store(&config));
        parts.insert(default_rate_limit_store(&lorebay_http::Config::default()));
        let identity = Arc::new(Identity::new(
            &config,
            "http://127.0.0.1:8080",
            dir.path(),
            &parts,
            org_tenant,
        )?);
        parts.insert(identity);
        let state = auth_state(&parts)?;
        Ok(Self::builder()
            .dir(dir)
            .state(state)
            .parts(Arc::new(parts))
            .records(records)
            .hold(hold)
            .map(map)
            .files_written(Arc::new(AtomicUsize::new(0)))
            .build())
    }

    pub fn take_records(&self) -> Vec<Vec<OperationWriteRecord>> {
        take(&mut *self.records.lock().unwrap_or_else(PoisonError::into_inner))
    }

    pub fn snapshot_records(&self) -> Vec<Vec<OperationWriteRecord>> {
        self.records
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub async fn create_org(&self, id: Uuid, slug: &str) -> Result<Tenant> {
        let details = TenantDetails::new(slug.to_owned(), TenantSlug::try_from(slug.to_owned())?)?;
        let tenant = self
            .state
            .library
            .run_write(async |write| {
                create_tenant(
                    write,
                    None,
                    NewTenant::builder()
                        .id(id.to_string())
                        .details(details)
                        .creator_person_id(None)
                        .build(),
                )
                .await
            })
            .await?;
        Ok(tenant)
    }

    pub async fn delete_org(&self, id: Uuid) -> Result<()> {
        self.state
            .library
            .run_write(async |write| {
                delete_tenant(write, None, &id.to_string(), TenantKind::Org).await
            })
            .await?;
        Ok(())
    }

    pub async fn apply_users(&self, org_id: Uuid, org_slug: &str, names: &[&str]) -> Result<()> {
        let hash = test_password_hash()?.expose().clone();
        let entries: Vec<_> = names
            .iter()
            .map(|name| serde_json::json!({ "username": name, "password_hash": hash }))
            .collect();
        let index = self.files_written.fetch_add(1, Ordering::Relaxed);
        let path = self.dir.path().join(format!("users-{index}.json"));
        fs::write(&path, serde_json::to_string(&entries)?)?;
        let accounts = UsersFileAccounts::load(&path, org_slug, self.map.clone()).await?;
        accounts.apply(&self.state, &org_id.to_string()).await
    }

    pub async fn start_job(&self, db: &TestDatabase) -> Result<RunningJobs> {
        let job = jobs(Duration::from_secs(60), Duration::from_secs(60))
            .into_iter()
            .find(|job| job.key() == "account_changes")
            .context("missing account_changes job")?;
        Ok(JobRunner::start(db.runner_settings(self.parts.clone()), vec![job]).await?)
    }

    pub async fn personal_tenant(&self, username: &str) -> Result<Tenant> {
        let transaction = self.state.database.connection().begin().await?;
        let tenant = resolve_tenant_slug(&transaction, username).await?;
        transaction.commit().await?;
        Ok(tenant)
    }

    pub async fn people_in(&self, tenant_id: &str) -> Result<Vec<Person>> {
        let transaction = self.state.database.connection().begin().await?;
        let people = people_in_tenant(&transaction, tenant_id).await?;
        transaction.commit().await?;
        Ok(people)
    }

    pub fn account_id_from_records(&self, personal_tenant_id: &str) -> Result<Uuid> {
        let records = self.snapshot_records();
        for commit in records {
            let matches_personal = commit.iter().any(|record| {
                record.operation == WriteOperation::CreateTenant
                    && record.scope == WriteScope::Tenant(personal_tenant_id.to_owned())
            });
            if matches_personal
                && let Some(create) = commit
                    .iter()
                    .find(|record| record.operation == WriteOperation::CreateAccount)
                && let WriteScope::Account(id) = &create.scope
            {
                return Ok(Uuid::parse_str(id)?);
            }
        }
        anyhow::bail!("missing CreateAccount record for personal tenant {personal_tenant_id}")
    }
}

impl CommitHold {
    pub fn arm(&self, nth: usize) -> oneshot::Receiver<()> {
        let (sender, receiver) = oneshot::channel();
        *self.aborted.lock().unwrap_or_else(PoisonError::into_inner) = Some(sender);
        self.count.store(0, Ordering::Release);
        self.target.store(nth, Ordering::Release);
        receiver
    }

    pub async fn wait_entered(&self) -> Result<()> {
        timeout(Duration::from_secs(10), self.entered.notified())
            .await
            .context("timed out waiting for held commit")
    }
}

impl UsersFileAccountMap for InMemoryAccountMap {
    fn all<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
    ) -> BoxFuture<'a, Result<BTreeMap<String, Uuid>>> {
        let snapshot = self
            .entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Box::pin(async move { Ok(snapshot) })
    }

    fn insert<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        name: &'a str,
        account_id: Uuid,
        _created_at: DateTime<FixedOffset>,
    ) -> BoxFuture<'a, Result<()>> {
        self.entries
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), account_id);
        Box::pin(async { Ok(()) })
    }
}

impl TestDatabase {
    pub fn runner_settings(&self, parts: Arc<Parts>) -> RunnerSettings {
        RunnerSettings::builder()
            .parts(parts)
            .database(self.database.clone())
            .leases(self.leases.clone())
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

pub(super) async fn with_database(
    scenario: impl AsyncFnOnce(&TestDatabase) -> Result<()>,
) -> Result<()> {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        let guard = postgres().await?;
        let url = Secret::from(guard.url());
        let db = open_database(
            url.clone(),
            Arc::new(PostgresLeases::new(url)),
            ObserverMode::Enabled,
        )
        .await?;
        let outcome = scenario(&db).await;
        if let Some(observer) = db.observer {
            observer.close().await?;
        }
        drop(db.database);
        guard.remove().await?;
        outcome
    } else {
        let guard = sqlite()?;
        let url = Secret::from(format!("sqlite://{}", guard.path().display()));
        let db = open_database(
            url,
            Arc::new(InProcessLeases::default()),
            ObserverMode::Disabled,
        )
        .await?;
        scenario(&db).await
    }
}

pub(super) fn past_org_id(index: u64) -> Uuid {
    Uuid::new_v7(Timestamp::from_unix(NoContext, 1_700_000_000 + index, 0))
}

pub(super) async fn until<T, Fut>(wait: Duration, mut observe: impl FnMut() -> Fut) -> Result<T>
where
    Fut: Future<Output = Result<Option<T>>>,
{
    timeout(wait, async {
        loop {
            if let Some(value) = observe().await? {
                return Ok(value);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("scenario timed out waiting for progress")?
}

pub(super) async fn wait_for_database_lock_waiters(
    database: &DatabaseConnection,
    count: usize,
    matches: impl Fn(&[String]) -> bool,
) -> Result<()> {
    let mut last = Vec::new();
    timeout(Duration::from_secs(10), async {
        loop {
            let waiting = database
                .query_all(
                    Query::select()
                        .column(Alias::new("query"))
                        .from(Alias::new("pg_stat_activity"))
                        .and_where(
                            Expr::col(Alias::new("datname"))
                                .eq(Func::cust(Alias::new("current_database"))),
                        )
                        .and_where(Expr::col(Alias::new("wait_event_type")).eq("Lock")),
                )
                .await?;
            last = waiting
                .into_iter()
                .map(|row| row.try_get_by_index(0).map_err(Into::into))
                .collect::<Result<Vec<String>>>()?;
            if last.len() == count && matches(&last) {
                return Ok(());
            }
            yield_now().await;
        }
    })
    .await
    .with_context(|| {
        format!("timed out waiting for {count} database lock waiters; last sample: {last:?}")
    })?
}

pub(super) async fn hold_row(
    observer: &DatabaseConnection,
    table: &str,
    (column, id): (&str, Uuid),
    lock: LockType,
) -> Result<DatabaseTransaction> {
    let transaction = observer
        .begin_with_options(TransactionOptions {
            isolation_level: Some(IsolationLevel::ReadCommitted),
            access_mode: Some(AccessMode::ReadWrite),
            sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
        })
        .await?;
    if observer.get_database_backend() == DbBackend::Postgres {
        let result = transaction
            .query_all(
                Query::select()
                    .column(Asterisk)
                    .from(Alias::new(table))
                    .and_where(Expr::col(Alias::new(column)).eq(id))
                    .lock_with_behavior(lock, LockBehavior::Nowait),
            )
            .await;
        if let Err(error) = result {
            transaction.rollback().await?;
            return Err(error.into());
        }
    }
    Ok(transaction)
}

pub(super) async fn probe_nowait(
    observer: &DatabaseConnection,
    table: &str,
    (column, id): (&str, Uuid),
    lock: LockType,
) -> Result<bool> {
    let transaction = observer.begin().await?;
    let result = transaction
        .query_all(
            Query::select()
                .column(Asterisk)
                .from(Alias::new(table))
                .and_where(Expr::col(Alias::new(column)).eq(id))
                .lock_with_behavior(lock, LockBehavior::Nowait),
        )
        .await;
    transaction.rollback().await?;
    match result {
        Ok(_) => Ok(true),
        Err(DbErr::Query(RuntimeErr::SqlxError(driver)))
            if driver
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref()
                == Some("55P03") =>
        {
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}

#[derive(Clone, Copy, Debug)]
enum ObserverMode {
    Disabled,
    Enabled,
}

struct Migrator;

// Single-owner one-shot drop guard; Clone would duplicate or race the abort signal.
#[derive(Debug)]
struct DropSignal(Option<oneshot::Sender<()>>);

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RecordingTransactions {
    database: Database,
    records: Records,
    hold: Arc<CommitHold>,
}

#[derive(Clone, Copy, Debug, Default)]
struct NoIdentity;

#[derive(Clone, Copy, Debug, Default)]
struct NoStorage;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut list: Vec<_> = [
            lorebay_core::migrations(),
            lorebay_auth::migrations(),
            lorebay_jobs::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect();
        list.sort_by(|left, right| left.name().cmp(right.name()));
        list
    }
}

impl Drop for DropSignal {
    fn drop(&mut self) {
        if let Some(sender) = self.0.take() {
            let _ = sender.send(());
        }
    }
}

impl DatabaseTransactions for RecordingTransactions {
    fn begin_read(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(begin_read(self.database.connection()).await?) })
    }

    fn end_read(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.commit().await?) })
    }

    fn begin_write(&self) -> BoxFuture<'_, Result<DatabaseTransaction>> {
        Box::pin(async { Ok(self.database.begin_write().await?) })
    }

    fn commit_write<'a>(
        &'a self,
        transaction: DatabaseTransaction,
        records: &'a [WriteRecord<'a>],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let target = self.hold.target.load(Ordering::Acquire);
            if target > 0 && self.hold.count.fetch_add(1, Ordering::AcqRel) + 1 == target {
                self.hold.target.store(0, Ordering::Release);
                let _signal = DropSignal(
                    self.hold
                        .aborted
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner)
                        .take(),
                );
                self.hold.entered.notify_one();
                pending::<()>().await;
            }
            self.database.commit_write(transaction).await?;
            let owned: Vec<_> = records
                .iter()
                .map(|record| OperationWriteRecord {
                    operation: record.operation,
                    caller: record.caller.cloned(),
                    scope: record.scope.clone(),
                    space_id: record.space_id.clone(),
                    refs: record.refs.to_vec(),
                })
                .collect();
            self.records
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(owned);
            Ok(())
        })
    }

    fn abandon_write(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.rollback().await?) })
    }
}

impl CallerResolver for NoIdentity {
    fn resolve<'a>(&'a self, _headers: &'a HeaderMap) -> BoxFuture<'a, Result<Option<Caller>>> {
        Box::pin(async { Ok(None) })
    }
}

impl SpaceRoles for NoIdentity {
    fn role<'a>(
        &'a self,
        _handle: OperationHandle<'a>,
        _person: &'a str,
        _space: &'a str,
    ) -> BoxFuture<'a, Result<Option<SpaceRole>>> {
        Box::pin(async { Ok(None) })
    }

    fn memberships<'a>(
        &'a self,
        _handle: OperationHandle<'a>,
        _request: MembershipPage<'a>,
    ) -> BoxFuture<'a, Result<Vec<Membership>>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl FileStorage for NoStorage {
    fn upload_url<'a>(&'a self, _upload: UploadSpec<'a>) -> BoxFuture<'a, Result<UploadRequest>> {
        Box::pin(async { anyhow::bail!("storage unused in auth tests") })
    }

    fn download_url<'a>(
        &'a self,
        _download: DownloadSpec<'a>,
    ) -> BoxFuture<'a, Result<DownloadRequest>> {
        Box::pin(async { anyhow::bail!("storage unused in auth tests") })
    }

    fn size<'a>(&'a self, _location: &'a str) -> BoxFuture<'a, Result<Option<u64>>> {
        Box::pin(async { Ok(None) })
    }

    fn delete<'a>(&'a self, _location: &'a str) -> BoxFuture<'a, Result<()>> {
        Box::pin(async { Ok(()) })
    }

    fn list<'a>(&'a self, _page: FilePage<'a>) -> BoxFuture<'a, Result<StoredFilePage>> {
        Box::pin(async {
            Ok(StoredFilePage {
                files: Vec::new(),
                next_cursor: None,
            })
        })
    }
}

async fn open_database(
    url: Secret<String>,
    leases: Arc<dyn JobLeases>,
    observer_mode: ObserverMode,
) -> Result<TestDatabase> {
    let raw_url = url.expose().clone();
    let options = DatabaseOptions::from_url(url)?;
    let admin = options.connect_for_migrations().await?;
    migrate(&admin, Migrator, HostMigrations::default()).await?;
    admin.close().await?;
    let database = Database::connect(&options).await?;
    let observer = match observer_mode {
        ObserverMode::Disabled => None,
        ObserverMode::Enabled => {
            let mut connect = ConnectOptions::new(raw_url);
            connect.max_connections(6);
            Some(SeaOrmDatabase::connect(connect).await?)
        }
    };
    Ok(TestDatabase::builder()
        .database(database)
        .observer(observer)
        .leases(leases)
        .build())
}

fn build_library_state(
    database: Database,
    records: Records,
    hold: Arc<CommitHold>,
) -> Result<LibraryState> {
    LibraryState::new(
        LibrarySettings::builder()
            .public_url("http://127.0.0.1:8080")
            .mcp_path("/mcp")
            .server_name("test")
            .server_version("0")
            .authorization_server("http://127.0.0.1:8080/api")
            .upload_size_limit(100_u64)
            .upload_url_lifetime(Duration::from_secs(30))
            .download_url_lifetime(Duration::from_secs(30))
            .inline_content_types(Vec::new())
            .abandoned_agent_file_lifetime(Duration::from_secs(60))
            .orphaned_file_lifetime(Duration::from_secs(60))
            .build(),
        LibraryInterfaces::builder()
            .caller(Arc::new(NoIdentity))
            .roles(Arc::new(NoIdentity))
            .database(Arc::new(
                RecordingTransactions::builder()
                    .database(database)
                    .records(records)
                    .hold(hold)
                    .build(),
            ))
            .storage(Arc::new(NoStorage))
            .build(),
    )
}

fn test_password_hash() -> Result<&'static Secret<String>> {
    static HASH: OnceLock<Secret<String>> = OnceLock::new();
    if let Some(hash) = HASH.get() {
        return Ok(hash);
    }
    let computed = hash_password("test-password")?;
    let _ = HASH.set(computed);
    HASH.get().context("password hash not initialized")
}
