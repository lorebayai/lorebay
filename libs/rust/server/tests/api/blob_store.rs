use std::fmt::Debug;
use std::fs::{self, OpenOptions};
use std::future::pending;
use std::io::Error;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Bytes;
use axum::http::{Uri, header};
use axum::response::{IntoResponse, Response};
use futures_util::future::BoxFuture;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_server::{Server, ServerCommand, ServerConfig};
use lorebay_storage::{
    BlobStore, BlobStoreKind, Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry,
    GeneratedKey, KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError,
    LocalKeyFile, Location, ObjectKind, PurgeClass, Root, S3Config, Scope, ScopeChain, ScopeKeys,
    ScopeKind, StorageError, WrappedKey, covering_tombstones, default_blob_store,
    default_key_provider, erase, journal_entry, purge_functions, record_bytes,
};
use lorebay_testkit::object_store::{LockMode, TestObjectStore, object_store};
use lorebay_types::SystemClock;
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbErr, DeriveIden};
use tokio::net::TcpListener;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request, stored_content};
use crate::helpers::Fixture;
use crate::listeners::{configure, serve};

const JOURNAL_GUARD: Duration = Duration::from_secs(8);
const JOURNAL_LOCK_XML: &str = "<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled><Rule><DefaultRetention><Mode>COMPLIANCE</Mode><Days>42</Days></DefaultRetention></Rule></ObjectLockConfiguration>";

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const JOB_TIMEOUT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

#[tokio::test]
async fn server_opens_blob_store_from_config() {
    let fixture = Fixture::new().await;
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    let blobs = fixture.directory.path().join("blobs");
    assert!(blobs.is_dir());
    assert_eq!(
        fs::metadata(&blobs).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(blobs.join("lorebay/.writes").is_dir());
    drop(router);
    fixture.close().await;

    let mut fixture = Fixture::new().await;
    let path = fixture.directory.path().join("a-file");
    fs::write(&path, b"occupied").unwrap();
    fixture.config.storage.path = Some(path.clone());
    let error = Server::builder(fixture.config.clone())
        .build()
        .await
        .err()
        .unwrap();
    let message = format!("{error:#}");
    assert!(message.contains("storage.path"), "{message}");
    assert!(message.contains(&path.display().to_string()), "{message}");
    fixture.close().await;

    let mut fixture = Fixture::new().await;
    fixture.config.storage.blob_store = BlobStoreKind::S3;
    fixture.config.storage.s3.region = Some("us-east-1".to_owned());
    let errors = Arc::new(AtomicUsize::new(0));
    let layer = MissingBucket(errors.clone());
    let router = Server::builder(fixture.config.clone())
        .build()
        .with_subscriber(tracing_subscriber::registry().with(layer))
        .await
        .unwrap();
    assert_eq!(errors.load(Ordering::SeqCst), 1);
    assert!(!fixture.directory.path().join("blobs").exists());
    drop(router);
    fixture.close().await;

    let mut fixture = Fixture::new().await;
    fixture.config.storage.blob_store = BlobStoreKind::S3;
    fixture.config.storage.s3.region = Some("us-east-1".to_owned());
    let refused = fixture.directory.path().join("refused");
    fixture.config.storage.root = "ext/lorebay".to_owned();
    fixture.config.data_directory = refused.clone();
    let error = Server::builder(fixture.config.clone())
        .build()
        .await
        .err()
        .unwrap();
    assert!(format!("{error:#}").contains("storage.root"), "{error:#}");
    assert!(!refused.exists());
    fixture.close().await;
}

#[tokio::test]
async fn server_runs_storage_jobs() {
    let mut fixture = Fixture::new().await;
    let blobs = fixture.directory.path().join("blobs");
    fixture.config.storage.path = Some(blobs.clone());
    let (store, orphan, purged) = write_orphan_and_purged(&fixture.config, &blobs).await;

    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    drop(router);

    let database = connect_fixture_database(&fixture).await;
    let db_now = database_now(database.connection()).await;
    database
        .write(async |tx| record_bytes(tx, &purged, PurgeClass::Hour, db_now).await)
        .await
        .unwrap();

    let mut config = fixture.config.clone();
    configure(&mut config);
    let mut serving = tokio::spawn(Server::builder(config).command(ServerCommand::Serve).run());
    wait_for_storage_jobs(
        &mut serving,
        store.as_ref(),
        orphan.as_str(),
        purged.as_str(),
    )
    .await;

    serving.abort();
    match serving.await {
        Ok(result) => result.unwrap(),
        Err(error) if error.is_cancelled() => {}
        Err(error) => panic!("server task failed: {error:?}"),
    }
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

struct MissingBucket(Arc<AtomicUsize>);

struct Message(bool);

impl<S: Subscriber> Layer<S> for MissingBucket {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            let mut message = Message(false);
            event.record(&mut message);
            if message.0 {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message"
            && format!("{value:?}").contains("`storage.s3.bucket` is not set")
        {
            self.0 = true;
        }
    }
}

async fn write_orphan_and_purged(
    config: &ServerConfig,
    blobs: &Path,
) -> (Arc<dyn BlobStore>, Location, Location) {
    let store = default_blob_store(&config.storage).await.unwrap();
    let root = Root::new(&config.storage.root).unwrap();
    let tenant = Scope::builder()
        .kind(ScopeKind::Tenant)
        .id(Uuid::now_v7())
        .build();
    let orphan = Location::new(&root, &tenant, ObjectKind::Versions, Uuid::now_v7()).unwrap();
    let purged = Location::new(&root, &tenant, ObjectKind::Versions, Uuid::now_v7()).unwrap();
    store
        .create(orphan.as_str(), Bytes::from_static(b"orphan"))
        .await
        .unwrap();
    store
        .create(purged.as_str(), Bytes::from_static(b"purged"))
        .await
        .unwrap();
    let file = OpenOptions::new()
        .write(true)
        .open(blobs.join(orphan.as_str()))
        .unwrap();
    file.set_modified(SystemTime::now() - 2 * DAY).unwrap();
    (store, orphan, purged)
}

async fn wait_for_storage_jobs(
    serving: &mut JoinHandle<anyhow::Result<()>>,
    store: &dyn BlobStore,
    orphan_location: &str,
    purged_location: &str,
) {
    timeout(JOB_TIMEOUT, async {
        loop {
            if serving.is_finished() {
                serving.await.unwrap().unwrap();
                panic!("server exited unexpectedly before storage jobs finished");
            }
            if matches!(
                store.read(orphan_location, None, 64).await,
                Err(StorageError::NotFound)
            ) && matches!(
                store.read(purged_location, None, 64).await,
                Err(StorageError::NotFound)
            ) {
                break;
            }
            sleep(POLL_INTERVAL).await;
        }
    })
    .await
    .unwrap();
}

async fn connect_fixture_database(fixture: &Fixture) -> Database {
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    Database::connect(&options).await.unwrap()
}

async fn database_now(db: &DatabaseConnection) -> SystemTime {
    let row = db
        .query_one(Query::select().expr(Expr::current_timestamp()))
        .await
        .unwrap()
        .unwrap();
    let now: DateTimeUtc = row.try_get_by_index(0).unwrap();
    now.into()
}

#[tokio::test]
async fn download_content_answers_503_when_keys_are_unavailable() {
    let mut fixture = Fixture::new().await;
    let (person, path) = stored_content(&fixture).await.unwrap();
    let provider = Arc::new(UnavailableKeys {
        inner: LocalKeyFile::new(Some(fixture.directory.path().join("keys"))),
        refusal: AtomicUsize::new(0),
    });
    configure(&mut fixture.config);
    let (serving, (public, _, _)) =
        serve(Server::builder(fixture.config.clone()).key_provider(provider.clone())).await;
    for (mode, delay) in [(1, "5"), (2, "1")] {
        provider.refusal.store(mode, Ordering::SeqCst);
        let response =
            mounted_request(public.unwrap(), ("GET", &path, Some(&person), "", "")).await;
        let problem = mounted_body(&response, 503);
        assert_eq!(problem["code"], "storage.keys_unavailable");
        assert_eq!(problem["exit_code"], 8);
        assert_eq!(
            problem["detail"],
            "Couldn't open this file. Try again in a moment."
        );
        assert!(
            response
                .to_ascii_lowercase()
                .contains(&format!("retry-after: {delay}\r\n")),
            "{response}"
        );
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

struct UnavailableKeys {
    inner: LocalKeyFile,
    refusal: AtomicUsize,
}

impl KeyProvider for UnavailableKeys {
    fn capabilities(&self) -> KeyProviderCapabilities {
        self.inner.capabilities()
    }

    fn generate<'a>(
        &'a self,
        context: &'a str,
    ) -> BoxFuture<'a, Result<GeneratedKey, KeyProviderError>> {
        self.inner.generate(context)
    }

    fn unwrap<'a>(
        &'a self,
        context: &'a str,
        wrapped: &'a WrappedKey,
    ) -> BoxFuture<'a, Result<KeyMaterial, KeyProviderError>> {
        Box::pin(async move {
            match self.refusal.load(Ordering::SeqCst) {
                0 => self.inner.unwrap(context, wrapped).await,
                1 => Err(KeyProviderError::Unavailable(
                    Error::other("provider unavailable").into(),
                )),
                _ => Err(KeyProviderError::Throttled(
                    Error::other("provider throttled").into(),
                )),
            }
        })
    }

    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>> {
        self.inner.wrap(context, key)
    }
}

#[tokio::test]
async fn server_refuses_timed_out_journal_at_start() {
    for (step, expected) in [
        (
            JournalStep::Lock,
            "erasure journal Object Lock check timed out",
        ),
        (JournalStep::Listing, "erasure journal listing timed out"),
    ] {
        let mut fixture = Fixture::new().await;
        let (endpoint, stalled, service) = journal_endpoint(step).await;
        fixture.config.storage.blob_store = BlobStoreKind::S3;
        fixture.config.storage.s3 = S3Config::builder()
            .bucket("objects")
            .journal_bucket("journal")
            .endpoint(endpoint)
            .region("us-east-1")
            .access_key_id("fake-access-key".to_owned())
            .secret_access_key("fake-secret-key".to_owned())
            .build();
        configure(&mut fixture.config);
        let events = Arc::new(AtomicUsize::new(0));
        let subscriber = tracing_subscriber::registry().with(StartupEvents {
            seen: events.clone(),
        });
        let mut starting = Box::pin(
            Server::builder(fixture.config.clone())
                .command(ServerCommand::Serve)
                .run()
                .with_subscriber(subscriber),
        );
        tokio::select! {
            _ = stalled.notified() => {},
            result = &mut starting => panic!("start finished before the held call: {result:?}"),
            _ = sleep(crate::STARTUP_TIMEOUT) => panic!("journal call did not arrive"),
        }
        let error = timeout(JOURNAL_GUARD, starting).await.unwrap().unwrap_err();
        let message = format!("{error:#}");
        assert!(message.contains(expected), "{message}");
        if matches!(step, JournalStep::Listing) {
            assert!(
                message.contains("could not re-apply the erasure journal"),
                "{message}"
            );
        }
        assert_eq!(events.load(Ordering::SeqCst), 0);
        service.abort();
        let _ = service.await;
        fixture.close().await;
    }
}

#[derive(Clone, Copy, Debug)]
enum JournalStep {
    Listing,
    Lock,
}

#[derive(Clone, Debug, TypedBuilder)]
struct StartupEvents {
    seen: Arc<AtomicUsize>,
}

impl<S: Subscriber> Layer<S> for StartupEvents {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if matches!(
            event.metadata().target(),
            "lorebay_server::builder" | "lorebay_server::listeners"
        ) {
            event.record(&mut self.clone());
        }
    }
}

impl Visit for StartupEvents {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message"
            && matches!(
                format!("{value:?}").trim_matches('"'),
                "listening" | "ready"
            )
        {
            self.seen.fetch_add(1, Ordering::SeqCst);
        }
    }
}

async fn journal_endpoint(step: JournalStep) -> (String, Arc<Notify>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let stalled = Arc::new(Notify::new());
    let observed = stalled.clone();
    let router = Router::new().fallback(move |uri: Uri| {
        let observed = observed.clone();
        async move {
            if matches!(step, JournalStep::Listing)
                && uri
                    .query()
                    .is_some_and(|query| query.contains("object-lock"))
            {
                return (
                    [(header::CONTENT_TYPE, "application/xml")],
                    JOURNAL_LOCK_XML,
                )
                    .into_response();
            }
            observed.notify_one();
            pending::<Response>().await
        }
    });
    let service = tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    (endpoint, stalled, service)
}

#[tokio::test]
async fn server_reapplies_erasure_journal_at_start() {
    let mut fixture = Fixture::new().await;
    let service = object_store().await.unwrap();
    let journal = service
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    fixture.config.storage.blob_store = BlobStoreKind::S3;
    fixture.config.storage.s3 = object_journal(&service, &journal);
    drop(
        Server::builder(fixture.config.clone())
            .build()
            .await
            .unwrap(),
    );
    let database = connect_fixture_database(&fixture).await;
    let store = default_blob_store(&fixture.config.storage).await.unwrap();
    let scope = Scope::builder()
        .kind(ScopeKind::Tenant)
        .id(Uuid::now_v7())
        .build();
    let record = journal_and_lose(&database, store.as_ref(), scope).await;
    let now = database_now(database.connection()).await;
    set_journal_mark(&database, now - 41 * DAY - Duration::from_secs(60)).await;
    let error = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("more than 41 days old"),
        "{error:#}"
    );
    set_journal_mark(&database, now - 40 * DAY).await;
    drop(
        Server::builder(fixture.config.clone())
            .build()
            .await
            .unwrap(),
    );
    assert_erasure_replayed(&fixture.config, &database, &record, scope).await;
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

#[derive(Clone, Copy, DeriveIden)]
enum JournalState {
    EntryId,
    ErasureEntries,
    ErasureJournalMark,
    ErasureTombstones,
    Id,
    Mark,
    PurgeRows,
    ScopeId,
    ScopeKeys,
    ScopeKind,
    TombstoneId,
}

fn object_journal(service: &TestObjectStore, journal: &str) -> S3Config {
    S3Config::builder()
        .bucket(service.bucket().to_owned())
        .journal_bucket(journal.to_owned())
        .endpoint(service.endpoint().to_owned())
        .region(service.region().to_owned())
        .access_key_id(service.access_key_id().to_owned())
        .secret_access_key(service.secret_access_key().to_owned())
        .build()
}

async fn lose_journal_erasure(database: &Database, record: &ErasureRecord, scope: Scope) {
    database
        .write(async |tx| {
            tx.execute(
                Query::delete()
                    .from_table(JournalState::PurgeRows)
                    .and_where(
                        Expr::col(JournalState::TombstoneId)
                            .is_in(record.tombstone_ids.iter().copied()),
                    ),
            )
            .await?;
            tx.execute(
                Query::delete()
                    .from_table(JournalState::ErasureTombstones)
                    .and_where(Expr::col(JournalState::EntryId).eq(record.entry_id)),
            )
            .await?;
            tx.execute(
                Query::delete()
                    .from_table(JournalState::ErasureEntries)
                    .and_where(Expr::col(JournalState::Id).eq(record.entry_id)),
            )
            .await?;
            tx.execute(
                Query::delete()
                    .from_table(JournalState::ScopeKeys)
                    .and_where(Expr::col(JournalState::ScopeKind).eq("tenant"))
                    .and_where(Expr::col(JournalState::ScopeId).eq(scope.id)),
            )
            .await?;
            Ok::<_, DbErr>(())
        })
        .await
        .unwrap();
}

async fn set_journal_mark(database: &Database, mark: SystemTime) {
    database
        .write(async |tx| {
            tx.execute(
                Query::update()
                    .table(JournalState::ErasureJournalMark)
                    .value(JournalState::Mark, DateTimeUtc::from(mark))
                    .and_where(Expr::col(JournalState::Id).eq(true)),
            )
            .await?;
            Ok::<_, DbErr>(())
        })
        .await
        .unwrap();
}

async fn assert_replayed_rows(database: &Database, record: &ErasureRecord) {
    let entry = database
        .connection()
        .query_one(
            Query::select()
                .column(JournalState::Id)
                .from(JournalState::ErasureEntries)
                .and_where(Expr::col(JournalState::Id).eq(record.entry_id)),
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(entry.try_get::<Uuid>("", "id").unwrap(), record.entry_id);
    let purges = database
        .connection()
        .query_all(
            Query::select()
                .column(JournalState::TombstoneId)
                .from(JournalState::PurgeRows)
                .and_where(
                    Expr::col(JournalState::TombstoneId)
                        .is_in(record.tombstone_ids.iter().copied()),
                ),
        )
        .await
        .unwrap();
    assert_eq!(purges.len(), record.tombstone_ids.len());
}

async fn journal_and_lose(
    database: &Database,
    store: &dyn BlobStore,
    scope: Scope,
) -> ErasureRecord {
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let record = database
        .write(async |tx| {
            erase(
                tx,
                &registry,
                &[Erasure::builder()
                    .scope(scope)
                    .tenant_id(scope.id)
                    .space_id(None)
                    .cause(ErasureCause::Deletion)
                    .class(PurgeClass::Day)
                    .build()],
                &ErasureParts::new(),
            )
            .await
        })
        .await
        .unwrap();
    journal_entry(database, store, &record).await.unwrap();
    lose_journal_erasure(database, &record, scope).await;
    assert!(
        covering_tombstones(database.connection(), &[scope])
            .await
            .unwrap()
            .is_empty()
    );
    record
}

async fn assert_erasure_replayed(
    config: &ServerConfig,
    database: &Database,
    record: &ErasureRecord,
    scope: Scope,
) {
    let tombstones = covering_tombstones(database.connection(), &[scope])
        .await
        .unwrap();
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].id, record.tombstone_ids[0]);
    assert_eq!(tombstones[0].scope, scope);
    assert_replayed_rows(database, record).await;
    let keys = ScopeKeys::new(
        database.clone(),
        default_key_provider(&config.storage),
        Arc::new(SystemClock),
    );
    let chain = ScopeChain::new(vec![scope]).unwrap();
    assert!(
        matches!(keys.for_read(&chain).await, Err(StorageError::ScopeErased(erased)) if erased == scope)
    );
}
