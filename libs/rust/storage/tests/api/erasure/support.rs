use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use futures_util::{FutureExt, future::BoxFuture};
use lorebay_database::Database;
use lorebay_jobs::{
    InProcessLeases, Job, JobLeases, JobRunner, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobPage, BlobStore, BlobStoreCapabilities, ByteStream, DeletionLate, Erasure, ErasureCause,
    ErasureParts, ErasureRecord, ErasureRegistry, JournalPage, KeyRange, Location, LocationOwner,
    Part, PurgeClass, PurgeFunction, PurgeJob, PurgeRequest, PurgeStep, Scope, ScopeKind,
    StorageError, Upload, erase, purge_functions, record_bytes,
};
use lorebay_types::Clock;
use opentelemetry::metrics::MeterProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Alias, Asterisk, ColumnDef, Expr, ExprTrait, Query, Table};
use sea_orm::{
    AccessMode, ConnectionTrait, DatabaseConnection, DatabaseTransaction, DbBackend, DeriveIden,
    IsolationLevel, SqliteTransactionMode, TransactionOptions, TransactionTrait,
};
use sea_orm_migration::SchemaManager;
use serde_json::Value;
use tokio::sync::Notify;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{KeyDatabase, TIMEOUT, TestClock};

pub struct Fixture {
    pub db: KeyDatabase,
    pub clock: Arc<TestClock>,
    pub records: Arc<Records>,
    pub registry: ErasureRegistry,
}

pub struct Records {
    pub kind: ScopeKind,
    pub trace: Mutex<Vec<Uuid>>,
    pub inject: Option<(Location, Arc<TestClock>)>,
    pub locations: Mutex<HashMap<String, Location>>,
    pub checkpoints: Mutex<Vec<bool>>,
    pub replayed: Mutex<Vec<Value>>,
    injected: AtomicBool,
}

pub struct Gate {
    pub entered: Notify,
    pub release: Notify,
    first: AtomicBool,
}

pub struct ObservedStore {
    pub inner: Arc<dyn BlobStore>,
    pub deletes: Mutex<Vec<String>>,
    pub swept: Notify,
    pub gate: Option<Arc<Gate>>,
    pub journal_failing: AtomicBool,
    pub failing_entries: Mutex<HashSet<Uuid>>,
}

#[derive(DeriveIden)]
pub enum Owned {
    Key,
    Location,
    ScopeId,
    Table,
}

impl Fixture {
    pub async fn new(kind: ScopeKind, inject: Option<(Location, Arc<TestClock>)>) -> Self {
        let db = KeyDatabase::new().await;
        let tx = write_tx(&db.database).await;
        SchemaManager::new(&tx)
            .create_table(
                Table::create()
                    .table(Owned::Table)
                    .col(ColumnDef::new(Owned::Key).text().not_null().primary_key())
                    .col(ColumnDef::new(Owned::ScopeId).uuid().not_null())
                    .col(ColumnDef::new(Owned::Location).text())
                    .to_owned(),
            )
            .await
            .unwrap();
        tx.commit().await.unwrap();
        let clock = Arc::new(TestClock::at(database_now(&db.database).await));
        let records = Records::new(kind, inject);
        let mut functions = purge_functions();
        functions.push(records.clone());
        let registry = ErasureRegistry::new(functions, vec![records.clone()]).unwrap();
        Self {
            db,
            clock,
            records,
            registry,
        }
    }

    pub async fn start(&self, jobs: Vec<Arc<dyn Job>>) -> RunningJobs {
        start(&self.db.runtime, jobs).await
    }

    pub async fn sentinel(&self) -> Location {
        let location = Location::ext(format!("ext/poll/{}", Uuid::now_v7())).unwrap();
        bytes(
            &self.db.database,
            &location,
            PurgeClass::Day,
            database_now(&self.db.database).await,
        )
        .await;
        location
    }

    pub async fn done(&self, location: &Location) -> bool {
        let row = self
            .db
            .database
            .query_one(
                Query::select()
                    .column(Alias::new("done_at"))
                    .from(Alias::new("purge_rows"))
                    .and_where(Expr::col(Alias::new("location")).eq(location.as_str())),
            )
            .await
            .unwrap()
            .unwrap();
        row.try_get::<Option<DateTimeWithTimeZone>>("", "done_at")
            .unwrap()
            .is_some()
    }

    pub fn job(&self, store: Arc<dyn BlobStore>) -> PurgeJob {
        PurgeJob::new(
            store,
            self.registry.clone(),
            self.clock.clone(),
            SdkMeterProvider::default().meter("storage-tests"),
            (&StorageSettings::default(), DeletionLate::default()),
        )
    }

    pub async fn erase(&self, scope: Scope, class: PurgeClass) -> ErasureRecord {
        self.erase_with(
            &[Erasure {
                scope,
                tenant_id: None,
                space_id: None,
                cause: ErasureCause::Erasure,
                class,
            }],
            &ErasureParts::new(),
        )
        .await
        .unwrap()
    }

    pub async fn erase_with(
        &self,
        erasures: &[Erasure],
        parts: &ErasureParts,
    ) -> Result<ErasureRecord, StorageError> {
        let result = self
            .db
            .runtime
            .write(async |tx| erase(tx, &self.registry, erasures, parts).await)
            .await
            .map_err(StorageError::from)?;
        let row = self
            .db
            .database
            .query_one(
                Query::select()
                    .column(Alias::new("created_at"))
                    .from(Alias::new("erasure_entries"))
                    .and_where(Expr::col(Alias::new("id")).eq(result.entry_id)),
            )
            .await
            .unwrap()
            .unwrap();
        let created: DateTimeWithTimeZone = row.try_get("", "created_at").unwrap();
        self.clock.set(self.clock.now().max(created.into()));
        Ok(result)
    }

    pub async fn rows(&self, scope: Scope, count: usize) {
        let tx = write_tx(&self.db.database).await;
        for start in (0..count).step_by(500) {
            let mut query = Query::insert();
            query
                .into_table(Owned::Table)
                .columns([Owned::Key, Owned::ScopeId, Owned::Location]);
            for index in start..(start + 500).min(count) {
                query.values_panic([
                    format!("{:05}-{}", index, scope.id).into(),
                    scope.id.into(),
                    Option::<String>::None.into(),
                ]);
            }
            tx.execute(&query).await.unwrap();
        }
        tx.commit().await.unwrap();
    }
}

impl Records {
    pub fn new(kind: ScopeKind, inject: Option<(Location, Arc<TestClock>)>) -> Arc<Self> {
        Arc::new(Self {
            kind,
            inject,
            trace: Mutex::new(Vec::new()),
            injected: AtomicBool::new(false),
            locations: Mutex::new(HashMap::new()),
            checkpoints: Mutex::new(Vec::new()),
            replayed: Mutex::new(Vec::new()),
        })
    }

    async fn before_chunk(&self, tx: &DatabaseTransaction) -> Result<(), StorageError> {
        let Some((location, clock)) = &self.inject else {
            return Ok(());
        };
        let pending = tx
            .query_one(
                Query::select()
                    .expr_as(Expr::col(Asterisk).count(), Alias::new("count"))
                    .from(Alias::new("purge_rows"))
                    .and_where(Expr::col(Alias::new("class")).eq("hour"))
                    .and_where(Expr::col(Alias::new("done_at")).is_null()),
            )
            .await
            .map_err(storage_error)?
            .ok_or(StorageError::Corrupt)?
            .try_get::<i64>("", "count")
            .map_err(storage_error)?;
        self.checkpoints.lock().unwrap().push(pending == 0);
        if !self.injected.swap(true, Ordering::SeqCst) {
            record_bytes(tx, location, PurgeClass::Hour, clock.now()).await?;
        }
        Ok(())
    }
}

impl Gate {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            entered: Notify::new(),
            release: Notify::new(),
            first: AtomicBool::new(true),
        })
    }

    pub async fn pause(&self) {
        if self.first.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            self.release.notified().await;
        }
    }
}

impl PurgeFunction for Records {
    fn name(&self) -> &'static str {
        "fixture.records"
    }
    fn scope_kind(&self) -> ScopeKind {
        self.kind
    }
    fn cause(&self) -> ErasureCause {
        ErasureCause::Erasure
    }

    fn split<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        scope: &'a Scope,
        after: Option<&'a str>,
        limit: u64,
    ) -> BoxFuture<'a, Result<Vec<KeyRange>, StorageError>> {
        async move {
            let keys = keys(tx, scope, after, None, limit + 1).await?;
            if keys.is_empty() || (after.is_none() && keys.len() as u64 <= limit) {
                return Ok(Vec::new());
            }
            Ok(vec![KeyRange {
                from: after.map(str::to_owned),
                to: if after.is_some() && keys.len() as u64 <= limit {
                    None
                } else {
                    keys.into_iter().take(limit as usize).next_back()
                },
            }])
        }
        .boxed()
    }

    fn purge<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        request: &'a PurgeRequest<'a>,
    ) -> BoxFuture<'a, Result<PurgeStep, StorageError>> {
        async move {
            self.trace.lock().unwrap().push(request.scope.id);
            self.before_chunk(tx).await?;
            let keys = keys(tx, request.scope, request.from, request.to, 1_000).await?;
            let locations = tx
                .query_all(
                    Query::select()
                        .column(Owned::Location)
                        .from(Owned::Table)
                        .and_where(Expr::col(Owned::Key).is_in(keys.clone())),
                )
                .await
                .map_err(storage_error)?;
            for row in locations {
                if let Some(location) = row
                    .try_get::<Option<String>>("", "location")
                    .map_err(storage_error)?
                {
                    let location = self
                        .locations
                        .lock()
                        .unwrap()
                        .get(&location)
                        .cloned()
                        .unwrap();
                    record_bytes(tx, &location, request.class, SystemTime::UNIX_EPOCH).await?;
                }
            }
            tx.execute(
                Query::delete()
                    .from_table(Owned::Table)
                    .and_where(Expr::col(Owned::Key).is_in(keys.clone())),
            )
            .await
            .map_err(storage_error)?;
            let last_key = keys.last().cloned();
            let done = keys.len() < 1_000;
            Ok(PurgeStep { done, last_key })
        }
        .boxed()
    }

    fn replay<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        part: &'a Value,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            self.replayed.lock().unwrap().push(part.clone());
            Ok(())
        }
        .boxed()
    }
}

impl LocationOwner for Records {
    fn names<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        locations: &'a [String],
    ) -> BoxFuture<'a, Result<HashSet<String>, StorageError>> {
        async move {
            let rows = tx
                .query_all(
                    Query::select()
                        .column(Owned::Location)
                        .from(Owned::Table)
                        .and_where(Expr::col(Owned::Location).is_in(locations.iter().cloned())),
                )
                .await
                .map_err(storage_error)?;
            rows.into_iter()
                .map(|row| row.try_get::<String>("", "location").map_err(storage_error))
                .collect()
        }
        .boxed()
    }
}

impl ObservedStore {
    pub fn new(inner: Arc<dyn BlobStore>, gate: Option<Arc<Gate>>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            gate,
            deletes: Mutex::new(Vec::new()),
            swept: Notify::new(),
            journal_failing: AtomicBool::new(false),
            failing_entries: Mutex::new(HashSet::new()),
        })
    }
}

impl BlobStore for ObservedStore {
    fn capabilities(&self) -> BlobStoreCapabilities {
        self.inner.capabilities()
    }
    fn abort<'a>(&'a self, upload: &'a Upload) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.abort(upload)
    }
    fn append_journal<'a>(
        &'a self,
        name: &'a str,
        entry: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        // A journal entry's name ends with its ID.
        let entry_fails = self
            .failing_entries
            .lock()
            .unwrap()
            .iter()
            .any(|id| name.ends_with(&id.to_string()));
        if entry_fails || self.journal_failing.load(Ordering::SeqCst) {
            return async { Err(StorageError::Other(anyhow::anyhow!("journal unavailable"))) }
                .boxed();
        }
        self.inner.append_journal(name, entry)
    }
    fn list_journal<'a>(
        &'a self,
        after: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<JournalPage, StorageError>> {
        self.inner.list_journal(after, cursor)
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
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<(), StorageError>> {
        self.inner.create(location, bytes)
    }
    fn create_multipart<'a>(
        &'a self,
        location: &'a str,
    ) -> BoxFuture<'a, Result<Upload, StorageError>> {
        self.inner.create_multipart(location)
    }
    fn delete<'a>(&'a self, location: &'a str) -> BoxFuture<'a, Result<(), StorageError>> {
        async move {
            self.deletes.lock().unwrap().push(location.to_owned());
            if let Some(gate) = &self.gate {
                gate.pause().await;
            }
            self.inner.delete(location).await
        }
        .boxed()
    }
    fn list<'a>(
        &'a self,
        prefix: &'a str,
        cursor: Option<&'a str>,
    ) -> BoxFuture<'a, Result<BlobPage, StorageError>> {
        async move {
            if cursor == Some("fixture-sweep-end") {
                self.swept.notify_one();
                return Ok(BlobPage {
                    objects: Vec::new(),
                    cursor: None,
                });
            }
            let mut page = self.inner.list(prefix, cursor).await?;
            if page.cursor.is_none() {
                page.cursor = Some("fixture-sweep-end".to_owned());
            }
            Ok(page)
        }
        .boxed()
    }
    fn put_part<'a>(
        &'a self,
        upload: &'a Upload,
        number: u32,
        bytes: Bytes,
    ) -> BoxFuture<'a, Result<Part, StorageError>> {
        self.inner.put_part(upload, number, bytes)
    }
    fn read<'a>(
        &'a self,
        location: &'a str,
        range: Option<Range<u64>>,
        max_bytes: u64,
    ) -> BoxFuture<'a, Result<ByteStream<'static>, StorageError>> {
        self.inner.read(location, range, max_bytes)
    }
}

pub async fn write_tx(db: &DatabaseConnection) -> DatabaseTransaction {
    db.begin_with_options(TransactionOptions {
        access_mode: (db.get_database_backend() == DbBackend::Postgres)
            .then_some(AccessMode::ReadWrite),
        isolation_level: (db.get_database_backend() == DbBackend::Postgres)
            .then_some(IsolationLevel::ReadCommitted),
        sqlite_transaction_mode: Some(SqliteTransactionMode::Immediate),
    })
    .await
    .unwrap()
}

pub async fn database_now(db: &impl ConnectionTrait) -> SystemTime {
    let row = db
        .query_one(Query::select().expr_as(Expr::current_timestamp(), Alias::new("now")))
        .await
        .unwrap()
        .unwrap();
    let now: DateTimeUtc = row.try_get("", "now").unwrap();
    now.into()
}

pub async fn mark(db: &DatabaseConnection) -> SystemTime {
    db.query_one(
        Query::select()
            .column(Alias::new("mark"))
            .from(Alias::new("erasure_journal_mark"))
            .and_where(Expr::col(Alias::new("id")).eq(true)),
    )
    .await
    .unwrap()
    .unwrap()
    .try_get::<DateTimeWithTimeZone>("", "mark")
    .unwrap()
    .into()
}

pub async fn set_mark(db: &DatabaseConnection, time: SystemTime) {
    let tx = write_tx(db).await;
    tx.execute(
        Query::update()
            .table(Alias::new("erasure_journal_mark"))
            .value(
                Alias::new("mark"),
                DateTimeWithTimeZone::from(DateTimeUtc::from(time)),
            )
            .and_where(Expr::col(Alias::new("id")).eq(true)),
    )
    .await
    .unwrap();
    tx.commit().await.unwrap();
}

pub async fn lose_entry(
    db: &DatabaseConnection,
    record: &ErasureRecord,
    restore: &[(Scope, Option<Vec<u8>>)],
) {
    let tx = write_tx(db).await;
    tx.execute(
        Query::delete()
            .from_table(Alias::new("purge_rows"))
            .and_where(
                Expr::col(Alias::new("tombstone_id")).is_in(record.tombstone_ids.iter().copied()),
            ),
    )
    .await
    .unwrap();
    tx.execute(
        Query::delete()
            .from_table(Alias::new("erasure_tombstones"))
            .and_where(Expr::col(Alias::new("entry_id")).eq(record.entry_id)),
    )
    .await
    .unwrap();
    tx.execute(
        Query::delete()
            .from_table(Alias::new("erasure_entries"))
            .and_where(Expr::col(Alias::new("id")).eq(record.entry_id)),
    )
    .await
    .unwrap();
    for (scope, wrapped_key) in restore {
        assert_eq!(scope.kind, ScopeKind::Version);
        if let Some(wrapped_key) = wrapped_key {
            tx.execute(
                Query::update()
                    .table(Alias::new("scope_keys"))
                    .value(Alias::new("wrapped_key"), wrapped_key.clone())
                    .and_where(Expr::col(Alias::new("scope_kind")).eq("version"))
                    .and_where(Expr::col(Alias::new("scope_id")).eq(scope.id)),
            )
            .await
            .unwrap();
        } else {
            tx.execute(
                Query::delete()
                    .from_table(Alias::new("scope_keys"))
                    .and_where(Expr::col(Alias::new("scope_kind")).eq("version"))
                    .and_where(Expr::col(Alias::new("scope_id")).eq(scope.id)),
            )
            .await
            .unwrap();
        }
    }
    tx.commit().await.unwrap();
}

pub async fn pending(db: &DatabaseConnection) -> i64 {
    count(db, "purge_rows", Some("done_at")).await
}

pub async fn count(db: &DatabaseConnection, table: &str, null: Option<&str>) -> i64 {
    let mut query = Query::select();
    query
        .expr_as(Expr::col(Asterisk).count(), Alias::new("count"))
        .from(Alias::new(table));
    if let Some(column) = null {
        query.and_where(Expr::col(Alias::new(column)).is_null());
    }
    db.query_one(&query)
        .await
        .unwrap()
        .unwrap()
        .try_get("", "count")
        .unwrap()
}

pub async fn bytes(
    db: &DatabaseConnection,
    location: &Location,
    class: PurgeClass,
    due_at: SystemTime,
) {
    let tx = write_tx(db).await;
    record_bytes(&tx, location, class, due_at).await.unwrap();
    tx.commit().await.unwrap();
}

pub async fn keys(
    tx: &DatabaseTransaction,
    scope: &Scope,
    after: Option<&str>,
    to: Option<&str>,
    limit: u64,
) -> Result<Vec<String>, StorageError> {
    let mut query = Query::select();
    query
        .column(Owned::Key)
        .from(Owned::Table)
        .and_where(Expr::col(Owned::ScopeId).eq(scope.id))
        .order_by(Owned::Key, sea_orm::Order::Asc)
        .limit(limit);
    if let Some(after) = after {
        query.and_where(Expr::col(Owned::Key).gt(after));
    }
    if let Some(to) = to {
        query.and_where(Expr::col(Owned::Key).lte(to));
    }
    tx.query_all(&query)
        .await
        .map_err(storage_error)?
        .into_iter()
        .map(|row| row.try_get("", "key").map_err(storage_error))
        .collect()
}

pub fn scope() -> Scope {
    Scope {
        kind: ScopeKind::Version,
        id: Uuid::now_v7(),
    }
}
pub fn storage_error(error: sea_orm::DbErr) -> StorageError {
    StorageError::Other(error.into())
}

pub async fn drain(job: &PurgeJob, database: &Database, admin: &DatabaseConnection) {
    let runner = start(database, vec![Arc::new(job.clone())]).await;
    until(async || pending(admin).await == 0).await;
    runner.stop().await;
}

pub fn postgres(db: &DatabaseConnection) -> bool {
    db.get_database_backend() == DbBackend::Postgres
}

pub async fn start(database: &Database, jobs: Vec<Arc<dyn Job>>) -> RunningJobs {
    let leases: Arc<dyn JobLeases> = Arc::new(InProcessLeases::default());
    JobRunner::start(
        RunnerSettings::builder()
            .parts(Arc::default())
            .database(database.clone())
            .leases(leases)
            .roles(vec![ProcessRole::Work])
            .build(),
        jobs,
    )
    .await
    .unwrap()
}

pub async fn until(mut condition: impl AsyncFnMut() -> bool) {
    timeout(TIMEOUT, async {
        while !condition().await {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}
