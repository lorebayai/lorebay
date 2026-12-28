use std::collections::BTreeMap;
use std::env;
use std::fmt::Debug;
use std::fs;
use std::future::ready;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::extract::FromRef;
use axum::http::{Extensions, HeaderMap, Method, StatusCode};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use jsonwebtoken::dangerous::insecure_decode_claims;
use lorebay_auth::{AuthState, Config as IdentityConfig, UsersFileAccountMap};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy, CallerResolver,
    DatabaseTransactions, LibraryInterfaces, LibrarySettings, LibraryState, NewTenant,
    OperationWriteRecord, Refusal, RefusalKind, WriteRecord, WriteScope, create_tenant,
    person_by_id,
};
use lorebay_database::{Database, DatabaseOptions, HostMigrations, begin_read, migrate};
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode};
use lorebay_server::{AppState, OssMigrator, Server, ServerBuilder, ServerConfig};
use lorebay_testkit::database::{
    PostgresDatabase, PostgresTemplate, SqliteFile, SqliteTemplate, postgres, sqlite,
};
use lorebay_testkit::fixture_password_hash;
use lorebay_types::Secret;
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DatabaseTransaction};
use sea_orm_migration::prelude::*;
use sea_orm_migration::schema::{text, timestamp_with_time_zone, uuid};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::runtime::Builder;
use tokio::sync::{Notify, oneshot};
use tokio::task::yield_now;
use tokio::time::timeout;
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::span::{Attributes, Id};
use tracing::{Dispatch, Event, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context as LayerContext, SubscriberExt};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use url::{Url, form_urlencoded};

use crate::STARTUP_TIMEOUT;
use crate::auth_boundary::{
    CREDENTIAL_CHALLENGE, CREDENTIAL_REDIRECT, CREDENTIAL_VERIFIER, SESSION_DEVICE,
    credential_body, credential_request, credential_request_with_device, mounted_body,
    mounted_request, mounted_request_at,
};

pub mod reference_host;

pub type ListenerAddresses = (Option<SocketAddr>, SocketAddr, Option<SocketAddr>);

pub const TEST_HASH_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

pub struct Fixture {
    pub config: ServerConfig,
    pub directory: TempDir,
    pub postgres: Option<PostgresDatabase>,
    _sqlite: Option<SqliteFile>,
}

// The SeaORM transaction span starts after pool acquisition and before BEGIN IMMEDIATE.
#[derive(Clone, Debug, Default)]
pub struct WriteBoundary {
    calls: Arc<AtomicUsize>,
    entered: Arc<Notify>,
    rollback_reported: Arc<AtomicBool>,
}

impl Fixture {
    pub async fn new() -> Self {
        Self::open(Schema::Migrated).await
    }

    pub async fn unmigrated() -> Self {
        Self::open(Schema::Empty).await
    }

    async fn open(schema: Schema) -> Self {
        static POSTGRES: PostgresTemplate = PostgresTemplate::new();
        static SQLITE: SqliteTemplate = SqliteTemplate::new();
        let directory = TempDir::new().unwrap();
        let (postgres, file, url) = if env::var("LOREBAY_TEST_DATABASE").as_deref()
            == Ok("postgres")
        {
            let database = match schema {
                Schema::Empty => postgres().await,
                Schema::Migrated => POSTGRES.copy(migrate_schema).await,
            }
            .unwrap();
            let url = database.url();
            (Some(database), None, url)
        } else {
            let file = match schema {
                Schema::Empty => sqlite().unwrap(),
                Schema::Migrated => SQLITE
                    .copy(async |path| migrate_schema(&format!("sqlite:{}", path.display())).await)
                    .await
                    .unwrap(),
            };
            let url = format!("sqlite:{}", file.path().display());
            (None, Some(file), url)
        };
        let config = ServerConfig::builder()
            .identity(
                IdentityConfig::builder()
                    .hash_key(Some(Secret::from(TEST_HASH_KEY.to_owned())))
                    .build(),
            )
            .database_url(Some(Secret::from(url)))
            .data_directory(directory.path())
            .build();
        Self {
            config,
            directory,
            postgres,
            _sqlite: file,
        }
    }

    pub async fn close(self) {
        if let Some(database) = self.postgres {
            database.remove().await.unwrap();
        }
    }
}

enum Schema {
    Empty,
    Migrated,
}

async fn migrate_schema(url: &str) -> Result<()> {
    let options = DatabaseOptions::from_url(Secret::from(url.to_owned()))?;
    let database = options.connect_for_migrations().await?;
    let migrated = migrate(&database, OssMigrator, HostMigrations::default()).await;
    database.close().await?;
    migrated?;
    Ok(())
}

pub fn write_users_file(directory: &Path, name: &str, usernames: &[&str]) -> PathBuf {
    let users = directory.join(name);
    let hash = fixture_password_hash("test-password").unwrap();
    let entries: Vec<_> = usernames
        .iter()
        .map(|username| json!({"username": username, "password_hash": hash}))
        .collect();
    fs::write(&users, Value::Array(entries).to_string()).unwrap();
    users
}

pub fn users_file_builder(config: ServerConfig) -> ServerBuilder {
    if config.users_file.is_some() {
        Server::builder(config)
            .migrations(HostMigrations::of::<TestHostMigrator>())
            .users_file_accounts(Arc::new(TestUsersFileAccountMap))
    } else {
        Server::builder(config)
    }
}

pub async fn sign_in_with(auth: &AuthState, username: &str) -> Result<String> {
    sign_in_with_namespace(auth, username, None).await
}

async fn sign_in_with_namespace(
    auth: &AuthState,
    username: &str,
    namespace: Option<&str>,
) -> Result<String> {
    let tokens = cli_credentials_for_namespace(auth, username, namespace).await?;
    Ok(tokens["access_token"]
        .as_str()
        .context("missing access token")?
        .to_owned())
}

pub async fn cli_credentials(auth: &AuthState, username: &str) -> Result<Value> {
    cli_credentials_for_namespace(auth, username, None).await
}

pub async fn cli_credentials_for_namespace(
    auth: &AuthState,
    username: &str,
    namespace: Option<&str>,
) -> Result<Value> {
    let session = credential_body(
        credential_request_with_device(
            auth,
            (
                Method::POST,
                "/me/sessions",
                json!({"method":"password","login":username,"password":"test-password"}),
                None,
            ),
            Some(SESSION_DEVICE),
        )
        .await?,
        StatusCode::CREATED,
    )
    .await?;
    let bearer = session["access_token"]
        .as_str()
        .context("missing browser token")?;
    let codes = credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                "/oauth/device",
                json!({"client_id":"lorebay-cli"}),
                None,
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    let user_code = codes["user_code"].as_str().context("missing user code")?;
    let path = format!("/me/device-requests/{user_code}");
    let org_slug = match namespace {
        Some(slug) => slug.to_owned(),
        None => approval_namespace(auth, bearer, &path).await?,
    };
    credential_body(
        credential_request(
            auth,
            (
                Method::POST,
                &path,
                json!({"decision":"confirm","namespace":org_slug}),
                Some(bearer),
            ),
        )
        .await?,
        StatusCode::OK,
    )
    .await?;
    credential_body(credential_request(auth, (Method::POST, "/oauth/token",
        json!({"grant_type":"urn:ietf:params:oauth:grant-type:device_code","client_id":"lorebay-cli",
            "device_code":codes["device_code"]}), None)).await?, StatusCode::OK).await
}

pub async fn network_cli_credentials(
    public: SocketAddr,
    internal: SocketAddr,
    api_base: &str,
) -> Value {
    let session = mounted_body(&mounted_request(internal, ("POST", "/v1/me/sessions", None,
        &format!("Content-Type: application/json\r\nLorebay-Device: {SESSION_DEVICE}\r\nLorebay-Client-Address: 127.0.0.1\r\n"),
        r#"{"method":"password","login":"alice","password":"test-password"}"#)).await, 201);
    let api = url::Url::parse(api_base).unwrap();
    let authority = &api[url::Position::BeforeHost..url::Position::AfterPort];
    let device_path = format!("{}/oauth/device", api.path().trim_end_matches('/'));
    let token_path = format!("{}/oauth/token", api.path().trim_end_matches('/'));
    let form_header = "Content-Type: application/x-www-form-urlencoded\r\n";
    let codes = mounted_body(
        &mounted_request_at(
            public,
            authority,
            (
                "POST",
                &device_path,
                None,
                form_header,
                "client_id=lorebay-cli",
            ),
        )
        .await,
        200,
    );
    mounted_body(
        &mounted_request(
            internal,
            (
                "POST",
                &format!(
                    "/v1/me/device-requests/{}",
                    codes["user_code"].as_str().unwrap()
                ),
                session["access_token"].as_str(),
                "Content-Type: application/json\r\nLorebay-Client-Address: 127.0.0.1\r\n",
                r#"{"decision":"confirm","namespace":"team"}"#,
            ),
        )
        .await,
        200,
    );
    let form = format!(
        "grant_type=urn:ietf:params:oauth:grant-type:device_code&client_id=lorebay-cli&device_code={}",
        codes["device_code"].as_str().unwrap()
    );
    mounted_body(
        &mounted_request_at(
            public,
            authority,
            ("POST", &token_path, None, form_header, &form),
        )
        .await,
        200,
    )
}

pub async fn sign_in_config(config: ServerConfig, username: &str) -> Result<String> {
    sign_in_config_with_namespace(config, username, None).await
}

pub async fn sign_in_config_for_namespace(
    config: ServerConfig,
    username: &str,
    namespace: &str,
) -> Result<String> {
    sign_in_config_with_namespace(config, username, Some(namespace)).await
}

async fn sign_in_config_with_namespace(
    config: ServerConfig,
    username: &str,
    namespace: Option<&str>,
) -> Result<String> {
    let (send, receive) = oneshot::channel();
    let router = users_file_builder(config)
        .initialize(move |state: &AppState| {
            let _ = send.send(AuthState::from_ref(state));
            Ok(())
        })
        .build()
        .await?;
    let auth = receive.await?;
    let result = sign_in_with_namespace(&auth, username, namespace).await;
    drop(router);
    auth.database.connection().clone().close().await?;
    result
}

pub async fn sign_in(fixture: &mut Fixture) -> String {
    let mut config = fixture.config.clone();
    config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "release-users.json",
        &["alice"],
    ));
    sign_in_config(config, "alice").await.unwrap()
}

pub struct TestUsersFileAccountMap;

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RecordingAccountMap {
    #[builder(default = Arc::default())]
    recorded: Arc<Mutex<BTreeMap<String, Uuid>>>,
}

impl RecordingAccountMap {
    pub fn accounts(&self) -> BTreeMap<String, Uuid> {
        self.recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl UsersFileAccountMap for RecordingAccountMap {
    fn all<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
    ) -> BoxFuture<'a, Result<BTreeMap<String, Uuid>>> {
        TestUsersFileAccountMap.all(transaction)
    }

    fn insert<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        name: &'a str,
        account_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> BoxFuture<'a, Result<()>> {
        self.recorded
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), account_id);
        TestUsersFileAccountMap.insert(transaction, name, account_id, created_at)
    }
}

impl UsersFileAccountMap for TestUsersFileAccountMap {
    fn all<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
    ) -> BoxFuture<'a, Result<BTreeMap<String, Uuid>>> {
        async move {
            let rows = transaction
                .query_all(
                    Query::select()
                        .columns([TestUsersFileAccount::Name, TestUsersFileAccount::AccountId])
                        .from(TestUsersFileAccount::Table),
                )
                .await?;
            rows.into_iter()
                .map(|row| Ok((row.try_get_by_index(0)?, row.try_get_by_index(1)?)))
                .collect()
        }
        .boxed()
    }

    fn insert<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        name: &'a str,
        account_id: Uuid,
        created_at: DateTimeWithTimeZone,
    ) -> BoxFuture<'a, Result<()>> {
        let name = name.to_owned();
        async move {
            transaction
                .execute(
                    Query::insert()
                        .into_table(TestUsersFileAccount::Table)
                        .columns([
                            TestUsersFileAccount::Name,
                            TestUsersFileAccount::AccountId,
                            TestUsersFileAccount::CreatedAt,
                        ])
                        .values_panic([name.into(), account_id.into(), created_at.into()]),
                )
                .await?;
            Ok(())
        }
        .boxed()
    }
}

struct TestHostMigrator;
struct CreateTestUsersFileAccounts;

#[async_trait::async_trait]
impl MigratorTrait for TestHostMigrator {
    fn migration_table_name() -> DynIden {
        Alias::new("test_host_migration").into_iden()
    }

    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        vec![Box::new(CreateTestUsersFileAccounts)]
    }
}

impl MigrationName for CreateTestUsersFileAccounts {
    fn name(&self) -> &str {
        "m20261208_01_create_test_users_file_accounts"
    }
}

#[async_trait::async_trait]
impl MigrationTrait for CreateTestUsersFileAccounts {
    async fn up(&self, manager: &SchemaManager) -> Result<(), DbErr> {
        manager
            .create_table(
                Table::create()
                    .table(TestUsersFileAccount::Table)
                    .col(text(TestUsersFileAccount::Name))
                    .col(uuid(TestUsersFileAccount::AccountId))
                    .col(timestamp_with_time_zone(TestUsersFileAccount::CreatedAt))
                    .primary_key(
                        Index::create()
                            .name("test_users_file_account_pkey")
                            .col(TestUsersFileAccount::Name),
                    )
                    .to_owned(),
            )
            .await
    }
}

#[derive(Clone, Copy, DeriveIden)]
enum TestUsersFileAccount {
    AccountId,
    CreatedAt,
    Name,
    Table,
}

impl WriteBoundary {
    pub fn dispatch(&self) -> Dispatch {
        Dispatch::new(tracing_subscriber::registry().with(self.clone()))
    }

    pub async fn wait(&self, count: usize) -> Result<()> {
        timeout(STARTUP_TIMEOUT, async {
            loop {
                let entered = self.entered.notified();
                if self.calls.load(Ordering::Acquire) >= count {
                    break;
                }
                entered.await;
            }
        })
        .await?;
        Ok(())
    }

    pub fn rollback_reported(&self) -> bool {
        self.rollback_reported.load(Ordering::Acquire)
    }
}

impl<S: Subscriber> Layer<S> for WriteBoundary {
    fn on_new_span(&self, attributes: &Attributes<'_>, _id: &Id, _context: LayerContext<'_, S>) {
        if attributes.metadata().target() != "sea_orm::database::transaction"
            || attributes.metadata().name() != "begin"
        {
            return;
        }
        let mut mode = TransactionMode::default();
        attributes.record(&mut mode);
        if mode.immediate {
            self.calls.fetch_add(1, Ordering::Release);
            self.entered.notify_one();
        }
    }

    fn on_event(&self, event: &Event<'_>, _context: LayerContext<'_, S>) {
        if event.metadata().target() == "lorebay_auth::org_write"
            && *event.metadata().level() == tracing::Level::WARN
        {
            self.rollback_reported.store(true, Ordering::Release);
        }
    }
}

pub async fn start_then_stop(config: ServerConfig) -> Result<()> {
    let (send, receive) = oneshot::channel();
    let router = users_file_builder(config)
        .initialize(move |state: &AppState| {
            let _ = send.send(AuthState::from_ref(state).database);
            Ok(())
        })
        .build()
        .await?;
    drop(router);
    receive.await?.connection().clone().close().await?;
    Ok(())
}

pub async fn seed_tenants(fixture: &Fixture, tenants: Vec<NewTenant>) -> Result<()> {
    let mut config = fixture.config.clone();
    config.org.bootstrap = false;
    start_then_stop(config).await?;
    let options = DatabaseOptions::from_url(
        fixture
            .config
            .database_url
            .clone()
            .context("missing database URL")?,
    )?;
    let database = Database::connect(&options).await?;
    let library = seed_library(fixture, &database).await?;
    let result = async {
        // Each tenant starts its own write entry; Core permits one tenant per entry.
        for input in tenants {
            library
                .run_write(async |write| create_tenant(write, None, input).await)
                .await?;
        }
        Ok::<_, anyhow::Error>(())
    }
    .await;
    database.connection().clone().close().await?;
    result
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

pub type Records = Arc<Mutex<Vec<Vec<OperationWriteRecord>>>>;

pub enum Commit {
    Fail,
    FailScope(WriteScope),
    Save,
}

struct Transactions {
    commit: Commit,
    database: Database,
    records: Records,
}

impl DatabaseTransactions for Transactions {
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
            if matches!(self.commit, Commit::Fail)
                || matches!(&self.commit, Commit::FailScope(scope) if records.iter().any(|record| record.scope == scope))
            {
                transaction.rollback().await?;
                anyhow::bail!("commit refused by host adapter");
            }
            self.database.commit_write(transaction).await?;
            self.records.lock().unwrap().push(
                records
                    .iter()
                    .map(|record| OperationWriteRecord {
                        work_transitions: Vec::new(),
                        deleted_space: None,
                        occurred_at: None,
                        operation: record.operation,
                        event_kind: record.event_kind,
                        caller: record.caller.cloned(),
                        scope: record.scope.clone(),
                        space_id: record.space_id.clone(),
                        refs: record.refs.to_vec(),
                        metadata: record.metadata.clone(),
                        fact_names: Default::default(),
                    })
                    .collect(),
            );
            Ok(())
        })
    }

    fn abandon_write(&self, transaction: DatabaseTransaction) -> BoxFuture<'_, Result<()>> {
        Box::pin(async move { Ok(transaction.rollback().await?) })
    }
}

pub async fn seed_library(fixture: &Fixture, database: &Database) -> Result<LibraryState> {
    recording_library(fixture, database, Records::default()).await
}

pub async fn recording_library(
    fixture: &Fixture,
    database: &Database,
    records: Records,
) -> Result<LibraryState> {
    let caller = Arc::new(NoIdentity);
    observed_library(fixture, database, records, Commit::Save, caller).await
}

pub async fn recording_library_with_settings(
    settings: LibrarySettings,
    database: &Database,
    records: Records,
) -> Result<LibraryState> {
    let interfaces = LibraryInterfaces::builder()
        .caller(Arc::new(NoIdentity))
        .database(Arc::new(Transactions {
            commit: Commit::Save,
            database: database.clone(),
            records,
        }))
        .build();
    LibraryState::new(settings, interfaces)
}

pub async fn rollback_library(
    fixture: &Fixture,
    database: &Database,
    records: Records,
) -> Result<LibraryState> {
    let caller = Arc::new(NoIdentity);
    observed_library(fixture, database, records, Commit::Fail, caller).await
}

pub async fn observed_library(
    fixture: &Fixture,
    database: &Database,
    records: Records,
    commit: Commit,
    caller: Arc<dyn CallerResolver>,
) -> Result<LibraryState> {
    let interfaces = test_interfaces(fixture, database, records, commit, caller).await?;
    build_test_library(interfaces)
}

pub(crate) async fn test_interfaces(
    _fixture: &Fixture,
    database: &Database,
    records: Records,
    commit: Commit,
    caller: Arc<dyn CallerResolver>,
) -> Result<LibraryInterfaces> {
    Ok(LibraryInterfaces::builder()
        .caller(caller)
        .database(Arc::new(Transactions {
            commit,
            database: database.clone(),
            records,
        }))
        .build())
}

fn build_test_library(interfaces: LibraryInterfaces) -> Result<LibraryState> {
    LibraryState::new(
        LibrarySettings::builder()
            .web_base("http://localhost")
            .public_url("http://127.0.0.1:8080".to_owned())
            .mcp_path("/mcp".to_owned())
            .server_name("test".to_owned())
            .server_version("0".to_owned())
            .authorization_server("http://127.0.0.1:8080/api".to_owned())
            .build(),
        interfaces,
    )
}

pub async fn wait_for_database_lock_waiters(
    database: &DatabaseConnection,
    count: usize,
    matches: impl Fn(&[String]) -> bool,
) -> Result<()> {
    let mut last = Vec::new();
    timeout(STARTUP_TIMEOUT, async {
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

pub fn settings_starter(
    config: ServerConfig,
    events: Sender<Result<()>>,
    released: Receiver<()>,
    boundary: WriteBoundary,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let result = (|| {
            let passed = Arc::new(AtomicBool::new(false));
            let gate = SettingsGate {
                begins: AtomicUsize::new(0),
                events: events.clone(),
                released: Mutex::new(released),
                passed: passed.clone(),
            };
            // Count SQLite attempts only after the gate receives release.
            let dispatch = Dispatch::new(tracing_subscriber::registry().with(gate).with(boundary));
            let runtime = Builder::new_current_thread().enable_all().build()?;
            let result = runtime.block_on(async {
                timeout(STARTUP_TIMEOUT, Server::builder(config).build())
                    .with_subscriber(dispatch)
                    .await
            });
            runtime.shutdown_timeout(Duration::from_secs(1));
            drop(result??);
            anyhow::ensure!(
                passed.load(Ordering::Acquire),
                "settings start did not cross the gate"
            );
            Ok(())
        })();
        let _ = events.send(result);
    })
}

#[derive(Default)]
struct TransactionMode {
    immediate: bool,
    write: bool,
}

impl Visit for TransactionMode {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "sqlite_transaction_mode" && format!("{value:?}") == "Some(Immediate)" {
            self.immediate = true;
        }
        if field.name() == "access_mode" && format!("{value:?}") == "Some(ReadWrite)" {
            self.write = true;
        }
    }
}

pub fn public_listener() -> (Dispatch, oneshot::Receiver<ListenerAddresses>) {
    let (send, receive) = oneshot::channel();
    let listener = Listening(Mutex::new(Some(send)));
    (
        Dispatch::new(tracing_subscriber::registry().with(listener)),
        receive,
    )
}

struct SettingsGate {
    begins: AtomicUsize,
    events: Sender<Result<()>>,
    released: Mutex<Receiver<()>>,
    passed: Arc<AtomicBool>,
}

impl<S: Subscriber> Layer<S> for SettingsGate {
    fn on_new_span(&self, attributes: &Attributes<'_>, _id: &Id, _context: LayerContext<'_, S>) {
        let mut mode = TransactionMode::default();
        attributes.record(&mut mode);
        if attributes.metadata().target() == "sea_orm::database::transaction"
            && attributes.metadata().name() == "begin"
            // Postgres migration savepoints are not runtime read-write transactions.
            && ((mode.immediate && self.begins.fetch_add(1, Ordering::AcqRel) == 1)
                || (mode.write && self.begins.fetch_add(1, Ordering::AcqRel) == 0))
            && self.events.send(Ok(())).is_ok()
            && self
                    .released
                    .lock()
                    .unwrap()
                    .recv_timeout(STARTUP_TIMEOUT)
                    .is_ok()
        {
            self.passed.store(true, Ordering::Release);
        }
    }
}

struct Listening(Mutex<Option<oneshot::Sender<ListenerAddresses>>>);

impl<S: Subscriber> Layer<S> for Listening {
    fn on_event(&self, event: &Event<'_>, _context: LayerContext<'_, S>) {
        if event.metadata().target() != "lorebay_server::listeners" {
            return;
        }
        let mut address = ListenerAddress::default();
        event.record(&mut address);
        if let Some(internal) = address.1
            && let Some(send) = self.0.lock().unwrap().take()
        {
            let _ = send.send((address.0, internal, address.2));
        }
    }
}

#[derive(Default)]
struct ListenerAddress(Option<SocketAddr>, Option<SocketAddr>, Option<SocketAddr>);

impl Visit for ListenerAddress {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "internal_listen_address" {
            self.1 = format!("{value:?}").parse().ok();
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "listen_address" {
            self.0 = value.parse().ok();
        } else if field.name() == "render_listen_address" {
            self.2 = value.parse().ok();
        }
    }
}

pub struct HostJob<F> {
    pub key: String,
    pub role: ProcessRole,
    pub lease: i32,
    pub started: Mutex<Option<F>>,
}

impl<F> Job for HostJob<F>
where
    F: FnOnce(&JobContext) -> Result<()> + Send,
{
    fn key(&self) -> &str {
        &self.key
    }
    fn role(&self) -> ProcessRole {
        self.role
    }
    fn mode(&self) -> RunMode {
        RunMode::Leased(LeaseKey::in_class(123, self.lease))
    }
    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let callback = self.started.lock().unwrap().take();
            if let Some(callback) = callback {
                callback(context)?;
            }
            context.stopped().await;
            Ok(())
        })
    }
}

pub fn host_job(
    key: impl Into<String>,
    role: ProcessRole,
    lease: i32,
    started: impl FnOnce(&JobContext) -> Result<()> + Send + 'static,
) -> Arc<dyn Job> {
    Arc::new(HostJob {
        key: key.into(),
        role,
        lease,
        started: Mutex::new(Some(started)),
    })
}

async fn approval_namespace(auth: &AuthState, bearer: &str, path: &str) -> Result<String> {
    let details = credential_body(
        credential_request(auth, (Method::GET, path, Value::Null, Some(bearer))).await?,
        StatusCode::OK,
    )
    .await?;
    let org_id = auth.org_tenant.get().context("missing org")?;
    let namespace = details["namespaces"]
        .as_array()
        .context("missing namespaces")?
        .iter()
        .find(|namespace| namespace["id"] == org_id)
        .context("missing org namespace")?["slug"]
        .as_str()
        .context("missing namespace slug")?;
    Ok(namespace.to_owned())
}

#[derive(Default)]
pub struct ReadPause {
    pub armed: AtomicBool,
    skip: AtomicUsize,
    pub entered: Notify,
    pub release: Notify,
}

impl ReadPause {
    pub fn arm_after(&self, calls: usize) {
        self.skip.store(calls, Ordering::SeqCst);
        self.arm();
    }

    pub fn arm(&self) {
        self.armed.store(true, Ordering::SeqCst);
    }
}

pub struct ConfigurableReadPolicy {
    pub override_permissions: AtomicBool,
    pub permissions: Vec<&'static str>,
    pub refuse_reads: AtomicBool,
    pub operation: &'static str,
    pub refusals: Vec<(&'static str, &'static str, &'static str)>,
    pub pause: Option<Arc<ReadPause>>,
}

impl ConfigurableReadPolicy {
    pub fn new(
        operation: &'static str,
        refusal_code: &'static str,
        refusal_sentence: &'static str,
        permissions: Vec<&'static str>,
    ) -> Self {
        Self {
            override_permissions: AtomicBool::new(false),
            permissions,
            refuse_reads: AtomicBool::new(false),
            operation,
            refusals: vec![(operation, refusal_code, refusal_sentence)],
            pause: None,
        }
    }

    pub fn with_refusal(
        mut self,
        operation: &'static str,
        code: &'static str,
        sentence: &'static str,
    ) -> Self {
        self.refusals.push((operation, code, sentence));
        self
    }

    pub fn with_pause(mut self, pause: Arc<ReadPause>) -> Self {
        self.pause = Some(pause);
        self
    }
}

impl CallerPolicy for ConfigurableReadPolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, Result<Vec<String>>> {
        if self.override_permissions.load(Ordering::SeqCst) {
            let names = self
                .permissions
                .iter()
                .map(|name| (*name).to_owned())
                .collect();
            return ready(Ok(names)).boxed();
        }
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, Result<Allowance>> {
        let operation = self.operation;
        let refusal = self
            .refusals
            .iter()
            .find(|(name, _, _)| call.operation == CallOperation::Read(name))
            .filter(|_| self.refuse_reads.load(Ordering::SeqCst))
            .copied();
        let pause = if call.operation == CallOperation::Read(operation) {
            self.pause.clone()
        } else {
            None
        };
        let tenant_id = call.caller.tenant_id.clone();
        let person_id = call.caller.person_id().to_owned();
        Box::pin(async move {
            if let Some(gate) = pause
                && gate
                    .skip
                    .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
                    .is_err()
                && gate.armed.swap(false, Ordering::SeqCst)
            {
                // Establish the transaction snapshot on Postgres before notifying the waiter.
                let _ = person_by_id(transaction, &tenant_id, &person_id).await?;
                gate.entered.notify_one();
                gate.release.notified().await;
            }
            Ok(if let Some((_, code, sentence)) = refusal {
                Allowance::Refused(
                    Refusal::builder()
                        .kind(RefusalKind::Rule)
                        .code(code)
                        .sentence(sentence)
                        .build(),
                )
            } else {
                Allowance::Allowed
            })
        })
    }
}

pub async fn browser_session(internal: SocketAddr, username: &str) -> String {
    browser_session_with(internal, username, None).await
}

pub async fn browser_session_with(
    internal: SocketAddr,
    username: &str,
    challenge: Option<&str>,
) -> String {
    let headers = format!(
        "Content-Type: application/json\r\nLorebay-Device: {SESSION_DEVICE}\r\nLorebay-Client-Address: 127.0.0.1\r\n"
    );
    let mut body = json!({"method": "password", "login": username, "password": "test-password"});
    if let Some(challenge) = challenge {
        body["fresh_challenge"] = json!(challenge);
    }
    let session = mounted_body(
        &mounted_request(
            internal,
            ("POST", "/v1/me/sessions", None, &headers, &body.to_string()),
        )
        .await,
        201,
    );
    session["access_token"].as_str().unwrap().to_owned()
}

pub async fn oauth_agent_connection(
    (public, internal): (SocketAddr, SocketAddr),
    person: &str,
    prompt: &Value,
    name: &str,
) -> String {
    let client = register_oauth_client(public, name).await;
    let code = consent_oauth_code(
        internal,
        person,
        &client,
        prompt["mcp_address"].as_str().unwrap(),
    )
    .await;
    exchange_oauth_code(public, &client, &code).await
}

pub async fn register_oauth_client(public: SocketAddr, name: &str) -> String {
    let registered = json_call(
        public,
        ("POST", "/api/oauth/register"),
        "",
        json!({
            "client_name": name,
            "redirect_uris": [CREDENTIAL_REDIRECT],
            "token_endpoint_auth_method": "none"
        }),
        201,
    )
    .await;
    registered["client_id"].as_str().unwrap().to_owned()
}

pub async fn consent_oauth_code(
    internal: SocketAddr,
    person: &str,
    client: &str,
    resource: &str,
) -> String {
    let consent = json_call(
        internal,
        ("POST", "/v1/namespaces/team/sign-ins"),
        person,
        json!({
            "request": {
                "client_id": client,
                "redirect_uri": CREDENTIAL_REDIRECT,
                "response_type": "code",
                "code_challenge": CREDENTIAL_CHALLENGE,
                "code_challenge_method": "S256",
                "resource": resource
            },
            "decision": "connect",
            "posts": false
        }),
        201,
    )
    .await;
    let redirect = Url::parse(consent["redirect"].as_str().unwrap()).unwrap();
    redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1
        .into_owned()
}

pub async fn exchange_oauth_code(public: SocketAddr, client: &str, code: &str) -> String {
    let form = form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("redirect_uri", CREDENTIAL_REDIRECT),
            ("code_verifier", CREDENTIAL_VERIFIER),
        ])
        .finish();
    let tokens = mounted_body(
        &mounted_request(
            public,
            (
                "POST",
                "/api/oauth/token",
                None,
                "Content-Type: application/x-www-form-urlencoded\r\n",
                &form,
            ),
        )
        .await,
        200,
    );
    tokens["access_token"].as_str().unwrap().to_owned()
}

pub async fn join_space_agent(
    public: SocketAddr,
    token: &str,
    space_id: &str,
    join: (&str, &str, u16),
) -> Value {
    let (name, join_code, status) = join;
    let path = format!("/api/v1/namespaces/team/spaces/{space_id}/join");
    json_call(
        public,
        ("POST", &path),
        token,
        json!({"name": name, "code": join_code}),
        status,
    )
    .await
}

pub async fn json_call(
    address: SocketAddr,
    target: (&str, &str),
    token: &str,
    body: Value,
    status: u16,
) -> Value {
    let bearer = (!token.is_empty()).then_some(token);
    let payload = if Value::is_null(&body) {
        String::new()
    } else {
        body.to_string()
    };
    let response = mounted_request(
        address,
        (
            target.0,
            target.1,
            bearer,
            "Content-Type: application/json\r\n",
            &payload,
        ),
    )
    .await;
    assert!(
        response.starts_with(&format!("HTTP/1.1 {status} ")),
        "{} {}: {response}",
        target.0,
        target.1
    );
    mounted_body(&response, status)
}

pub fn mcp_team_path(token: &str) -> String {
    let claims = insecure_decode_claims::<Value>(token).unwrap();
    let tenant_id = claims["tenant_id"].as_str().unwrap();
    format!("/mcp/team/{tenant_id}")
}

pub async fn mcp_tool_call(
    public: SocketAddr,
    token: &str,
    name: &str,
    arguments: Value,
) -> String {
    let path = mcp_team_path(token);
    let payload = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}}).to_string();
    mounted_request(
        public,
        (
            "POST",
            &path,
            Some(token),
            "Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMcp-Protocol-Version: 2025-03-26\r\nMcp-Method: tools/call\r\n",
            &payload,
        ),
    )
    .await
}
