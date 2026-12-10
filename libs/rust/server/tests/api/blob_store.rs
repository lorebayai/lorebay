use std::fmt::Debug;
use std::fs::{self, OpenOptions};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, SystemTime};

use axum::body::Bytes;
use lorebay_database::{Database, DatabaseOptions};
use lorebay_server::{Server, ServerCommand, ServerConfig};
use lorebay_storage::{
    BlobStore, BlobStoreKind, Location, ObjectKind, PurgeClass, Root, Scope, ScopeKind,
    StorageError, default_blob_store, record_bytes,
};
use sea_orm::prelude::DateTimeUtc;
use sea_orm::sea_query::{Expr, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use uuid::Uuid;

use crate::helpers::Fixture;
use crate::listeners::configure;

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
