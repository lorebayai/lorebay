use std::fmt::Debug;
use std::fs::{self, OpenOptions};
use std::future::pending;
use std::io::Error;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use axum::Router;
use axum::body::Bytes;
use axum::http::{Uri, header};
use axum::response::{IntoResponse, Response};
use futures_util::future::BoxFuture;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_server::{Server, ServerCommand, ServerConfig};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, BlobStoreKind, Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry,
    GeneratedKey, KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError,
    LocalKeyFile, Location, ObjectKind, PurgeClass, Root, S3Config, Scope, ScopeKind, StorageError,
    TOKEN_SIGNING_CONTEXT, WrappedKey, covering_tombstones, default_blob_store, erase,
    journal_entry, purge_functions, record_bytes,
};
use lorebay_testkit::object_store::{LockMode, TestObjectStore, object_store};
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
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request, stored_content};
use crate::helpers::{Fixture, public_listener};
use crate::listeners::{configure, serve};
use crate::notifications::serve_auth;

const JOURNAL_GUARD: Duration = Duration::from_secs(8);
const JOURNAL_LOCK_XML: &str = "<ObjectLockConfiguration><ObjectLockEnabled>Enabled</ObjectLockEnabled><Rule><DefaultRetention><Mode>COMPLIANCE</Mode><Days>42</Days></DefaultRetention></Rule></ObjectLockConfiguration>";

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const JOB_TIMEOUT: Duration = Duration::from_secs(15);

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
    let layer = MissingKey(errors.clone(), "storage.s3.bucket");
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
    configure(&mut fixture.config);
    let blobs = fixture.directory.path().join("blobs");
    fixture.config.storage.path = Some(blobs.clone());
    let (store, orphan, purged) = write_orphan_and_purged(&fixture.config, &blobs).await;
    // The row goes through the server's own database: a second SQLite connection beside it can
    // find the file locked.
    let builder = Server::builder(fixture.config.clone());
    let (serving, _, auth) = serve_auth(builder).await.unwrap();
    let now = database_now(auth.database.connection()).await;

    auth.database
        .write(async |tx| record_bytes(tx, &purged, PurgeClass::Hour, now).await)
        .await
        .unwrap();

    timeout(JOB_TIMEOUT, async {
        for location in [orphan, purged] {
            while !matches!(
                store.read(location.as_str(), None, 64).await,
                Err(StorageError::NotFound)
            ) {
                sleep(Duration::from_millis(50)).await;
            }
        }
    })
    .await
    .unwrap();
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

/// An object no record names, old enough for the orphan scan, and one to record as purged.
async fn write_orphan_and_purged(
    config: &ServerConfig,
    blobs: &Path,
) -> (Arc<dyn BlobStore>, Location, Location) {
    let store = default_blob_store(&config.storage, StorageSettings::default().storage_timeout)
        .await
        .unwrap();
    let root = Root::new(&config.storage.root).unwrap();
    let tenant = Scope::builder()
        .kind(ScopeKind::Tenant)
        .id(Uuid::now_v7())
        .build();
    let [orphan, purged] =
        [(); 2].map(|()| Location::new(&root, &tenant, ObjectKind::Versions, Uuid::now_v7()));
    let (orphan, purged) = (orphan.unwrap(), purged.unwrap());
    for location in [&orphan, &purged] {
        let bytes = Bytes::from_static(b"left behind");
        store.create(location.as_str(), bytes).await.unwrap();
    }
    let file = OpenOptions::new()
        .write(true)
        .open(blobs.join(orphan.as_str()))
        .unwrap();
    file.set_modified(SystemTime::now() - 2 * DAY).unwrap();
    (store, orphan, purged)
}

#[tokio::test]
async fn server_starts_and_refuses_store_calls_when_static_s3_key_is_incomplete() {
    for (id, secret, missing) in [
        (Some("id"), None, "storage.s3.secret_access_key"),
        (None, Some("secret"), "storage.s3.access_key_id"),
    ] {
        let mut fixture = Fixture::new().await;
        fixture.config.storage.blob_store = BlobStoreKind::S3;
        let s3 = &mut fixture.config.storage.s3;
        s3.region = Some("us-east-1".to_owned());
        s3.bucket = Some("lorebay".to_owned());
        s3.journal_bucket = Some("journal".to_owned());
        // A lock check would fail on this closed port and stop the start.
        s3.endpoint = Some("http://127.0.0.1:1".to_owned());
        s3.access_key_id = id.map(|id: &str| id.to_owned().into());
        s3.secret_access_key = secret.map(|secret: &str| secret.to_owned().into());
        let errors = Arc::new(AtomicUsize::new(0));
        let layer = MissingKey(errors.clone(), missing);
        let router = Server::builder(fixture.config.clone())
            .build()
            .with_subscriber(tracing_subscriber::registry().with(layer))
            .await
            .unwrap();
        assert_eq!(errors.load(Ordering::SeqCst), 1);
        let store = default_blob_store(
            &fixture.config.storage,
            StorageSettings::default().storage_timeout,
        )
        .await
        .unwrap();
        assert!(store.capabilities().erasure_journal.is_none());
        for call in [
            store.create("lorebay/refused", Bytes::from_static(b"x")),
            store.append_journal("refused", Bytes::from_static(b"x")),
        ] {
            let error = call.await.unwrap_err();
            assert!(
                matches!(error, StorageError::NotConfigured(key) if key == missing),
                "{error}"
            );
        }
        drop(router);
        fixture.close().await;
    }
}

struct MissingKey(Arc<AtomicUsize>, &'static str);

struct Message(&'static str, bool);

impl<S: Subscriber> Layer<S> for MissingKey {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        if *event.metadata().level() == Level::ERROR {
            let mut message = Message(self.1, false);
            event.record(&mut message);
            if message.1 {
                self.0.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

impl Visit for Message {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message"
            && format!("{value:?}").contains(&format!("`{}` is not set", self.0))
        {
            self.1 = true;
        }
    }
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
async fn signing_key_calls_follow_provider_timeout() {
    let mut fixture = Fixture::new().await;
    fixture.config.capacity.advanced.keys.provider_timeout = Some("100ms".into());
    let provider = Arc::new(SlowTokenKeys {
        inner: LocalKeyFile::new(Some(fixture.directory.path().join("keys"))),
        slow_wrap: AtomicBool::new(true),
        slow_unwrap: AtomicBool::new(false),
    });
    let error = Server::builder(fixture.config.clone())
        .key_provider(provider.clone())
        .build()
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("could not wrap token-signing key"),
        "{error:#}"
    );

    provider.slow_wrap.store(false, Ordering::SeqCst);
    provider.slow_unwrap.store(true, Ordering::SeqCst);
    let error = Server::builder(fixture.config.clone())
        .key_provider(provider.clone())
        .build()
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("could not unwrap newly wrapped token-signing key"),
        "{error:#}"
    );

    provider.slow_unwrap.store(false, Ordering::SeqCst);
    drop(
        Server::builder(fixture.config.clone())
            .key_provider(provider.clone())
            .build()
            .await
            .unwrap(),
    );

    provider.slow_unwrap.store(true, Ordering::SeqCst);
    let error = Server::builder(fixture.config.clone())
        .key_provider(provider.clone())
        .build()
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("could not unwrap token-signing key"),
        "{error:#}"
    );
    fixture.close().await;
}

struct SlowTokenKeys {
    inner: LocalKeyFile,
    slow_wrap: AtomicBool,
    slow_unwrap: AtomicBool,
}

impl KeyProvider for SlowTokenKeys {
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
            if context == TOKEN_SIGNING_CONTEXT && self.slow_unwrap.load(Ordering::SeqCst) {
                sleep(Duration::from_millis(400)).await;
            }
            self.inner.unwrap(context, wrapped).await
        })
    }

    fn wrap<'a>(
        &'a self,
        context: &'a str,
        key: &'a KeyMaterial,
    ) -> BoxFuture<'a, Result<WrappedKey, KeyProviderError>> {
        Box::pin(async move {
            if context == TOKEN_SIGNING_CONTEXT && self.slow_wrap.load(Ordering::SeqCst) {
                sleep(Duration::from_millis(400)).await;
            }
            self.inner.wrap(context, key).await
        })
    }
}

#[tokio::test]
async fn server_refuses_timed_out_journal_at_start() {
    for (step, expected) in [
        (JournalStep::Lock, "Object Lock check timed out"),
        (JournalStep::Listing, "journal listing timed out"),
    ] {
        let mut fixture = Fixture::new().await;
        let (config, stalled, service) = journal_endpoint(step).await;
        fixture.config.storage.blob_store = BlobStoreKind::S3;
        fixture.config.storage.s3 = config;
        configure(&mut fixture.config);
        let (dispatch, mut listening) = public_listener();
        let mut starting = Box::pin(
            Server::builder(fixture.config.clone())
                .command(ServerCommand::Serve)
                .run()
                .with_subscriber(dispatch),
        );
        tokio::select! {
            _ = stalled.notified() => {},
            result = &mut starting => panic!("start finished before the held call: {result:?}"),
            _ = sleep(crate::STARTUP_TIMEOUT) => panic!("journal call did not arrive"),
        }
        let error = timeout(JOURNAL_GUARD, starting).await.unwrap().unwrap_err();
        assert!(format!("{error:#}").contains(expected), "{error:#}");
        assert!(listening.try_recv().is_err());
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

async fn journal_endpoint(step: JournalStep) -> (S3Config, Arc<Notify>, JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let config = S3Config::builder()
        .bucket("objects")
        .journal_bucket("journal")
        .endpoint(format!("http://{}", listener.local_addr().unwrap()))
        .region("us-east-1")
        .access_key_id("fake-access-key".to_owned())
        .secret_access_key("fake-secret-key".to_owned())
        .build();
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
    (config, stalled, service)
}

#[tokio::test]
async fn server_reapplies_erasure_journal_at_start() {
    let mut fixture = Fixture::new().await;
    let service = object_store().await.unwrap();
    let journal = service
        .locked_bucket(LockMode::Compliance, 60)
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
    let store = default_blob_store(
        &fixture.config.storage,
        StorageSettings::default().storage_timeout,
    )
    .await
    .unwrap();
    let scope = Scope::builder()
        .kind(ScopeKind::Tenant)
        .id(Uuid::now_v7())
        .build();
    let record = journal_and_lose(&database, store.as_ref(), scope).await;
    let now = database_now(database.connection()).await;
    for age in [59 * DAY + Duration::from_secs(60), 50 * DAY] {
        set_journal_mark(&database, now - age).await;
        let starting = Server::builder(fixture.config.clone()).build().await;
        if age > 59 * DAY {
            let error = starting.unwrap_err();
            assert!(
                format!("{error:#}").contains("more than 59 days old"),
                "{error:#}"
            );
        } else {
            drop(starting.unwrap());
            let restored = covering_tombstones(database.connection(), &[scope])
                .await
                .unwrap();
            assert_eq!(
                restored.iter().map(|row| row.id).collect::<Vec<_>>(),
                record.tombstone_ids
            );
        }
    }
    database.connection().clone().close().await.unwrap();
    fixture.close().await;
}

#[derive(Clone, Copy, DeriveIden)]
enum JournalState {
    ErasureEntries,
    ErasureJournalMark,
    ErasureTombstones,
    Id,
    Mark,
    PurgeRows,
    ScopeKeys,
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

async fn journal_and_lose(
    database: &Database,
    store: &dyn BlobStore,
    scope: Scope,
) -> ErasureRecord {
    let registry = ErasureRegistry::new(purge_functions(), Vec::new()).unwrap();
    let erasure = Erasure {
        scope,
        tenant_id: Some(scope.id),
        space_id: None,
        cause: ErasureCause::Deletion,
        class: PurgeClass::Day,
    };
    let record = database
        .write(async |tx| erase(tx, &registry, &[erasure], &ErasureParts::new()).await)
        .await
        .unwrap();
    journal_entry(
        database,
        store,
        StorageSettings::default().storage_timeout,
        &record,
    )
    .await
    .unwrap();
    database
        .write(async |tx| {
            for table in [
                JournalState::PurgeRows,
                JournalState::ErasureTombstones,
                JournalState::ErasureEntries,
                JournalState::ScopeKeys,
            ] {
                tx.execute(Query::delete().from_table(table)).await?;
            }
            Ok::<_, DbErr>(())
        })
        .await
        .unwrap();
    assert!(
        covering_tombstones(database.connection(), &[scope])
            .await
            .unwrap()
            .is_empty()
    );
    record
}
