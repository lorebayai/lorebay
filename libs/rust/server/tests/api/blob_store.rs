use std::fmt::Debug;
use std::fs;
use std::io::Error;
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_server::Server;
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, BlobStoreKind, Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry,
    GeneratedKey, KeyMaterial, KeyProvider, KeyProviderCapabilities, KeyProviderError,
    LocalKeyFile, PurgeClass, S3Config, Scope, ScopeKind, WrappedKey, covering_tombstones,
    default_blob_store, erase, journal_entry, purge_functions,
};
use lorebay_testkit::object_store::{LockMode, TestObjectStore, object_store};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbErr, DeriveIden};
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request, stored_content};
use crate::helpers::Fixture;
use crate::listeners::{configure, serve};

const DAY: Duration = Duration::from_secs(24 * 60 * 60);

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
async fn server_refuses_key_file_others_can_read() {
    let mut fixture = Fixture::new().await;
    let path = fixture.directory.path().join("keys");
    fixture.config.storage.key_file = Some(path.clone());
    fs::write(&path, b"private keys").unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let error = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap_err();
    let message = format!("{error:#}");
    assert!(
        message.contains("could not open the local key file"),
        "{message}"
    );
    assert!(message.contains(&path.display().to_string()), "{message}");
    assert!(message.contains("0600"), "{message}");
    fixture.close().await;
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
    let store = default_blob_store(&fixture.config.storage, &StorageSettings::default())
        .await
        .unwrap();
    let scope = Scope::builder()
        .kind(ScopeKind::Tenant)
        .id(Uuid::now_v7())
        .build();
    let record = journal_and_lose(&database, store.as_ref(), scope).await;
    let now = database_now(database.connection()).await;
    for age in [41 * DAY + Duration::from_secs(60), 40 * DAY] {
        set_journal_mark(&database, now - age).await;
        let starting = Server::builder(fixture.config.clone()).build().await;
        if age > 41 * DAY {
            let error = starting.unwrap_err();
            assert!(
                format!("{error:#}").contains("more than 41 days old"),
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
        covers_record: None,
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
