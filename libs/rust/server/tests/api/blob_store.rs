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
    BlobStore, BlobStoreKind, Erasure, ErasureCause, ErasureParts, ErasureRecord, ErasureRegistry,
    Location, ObjectKind, PurgeClass, Root, Scope, ScopeChain, ScopeKeys as StorageScopeKeys,
    ScopeKind, StorageError, covering_tombstones, default_blob_store, default_key_provider, erase,
    journal_entry, purge_functions, record_bytes,
};
use lorebay_testkit::object_store::{LockMode, TestObjectStore, object_store};
use lorebay_types::SystemClock;
use sea_orm::prelude::{DateTimeUtc, DateTimeWithTimeZone};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbErr};
use sea_orm_migration::prelude::DeriveIden;
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use tracing::field::{Field, Visit};
use tracing::instrument::WithSubscriber;
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::{Context, SubscriberExt};
use uuid::Uuid;

use crate::helpers::{Fixture, start_then_stop};
use crate::listeners::configure;

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const JOB_TIMEOUT: Duration = Duration::from_secs(15);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const TENANT_SCOPE_KIND: &str = "tenant";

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
async fn server_reapplies_erasure_journal_at_start() {
    let mut fixture = Fixture::new().await;
    let service = object_store().await.unwrap();
    let journal_bucket = service
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    configure_s3_journal(&mut fixture.config, &service, &journal_bucket);

    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    drop(router);

    let database = connect_fixture_database(&fixture).await;
    let store = default_blob_store(&fixture.config.storage).await.unwrap();
    let scope = Scope::builder()
        .kind(ScopeKind::Tenant)
        .id(Uuid::now_v7())
        .build();
    let record = erase_and_journal(&database, store.as_ref(), scope).await;
    lose_erasure(&database, &record, scope).await;
    assert!(
        covering_tombstones(database.connection(), &[scope])
            .await
            .unwrap()
            .is_empty()
    );

    let db_now = database_now(database.connection()).await;
    set_journal_mark(&database, db_now - 41 * DAY - Duration::from_secs(60)).await;
    let error = start_then_stop(fixture.config.clone()).await.unwrap_err();
    assert!(
        format!("{error:#}").contains("more than 41 days old"),
        "{error:#}"
    );

    set_journal_mark(&database, db_now - 40 * DAY).await;
    let router = Server::builder(fixture.config.clone())
        .build()
        .await
        .unwrap();
    drop(router);
    assert_erasure_restored(&fixture.config, &database, scope).await;

    database.connection().clone().close().await.unwrap();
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

#[derive(Clone, Copy, DeriveIden)]
enum ErasureEntries {
    Id,
    Table,
}

#[derive(Clone, Copy, DeriveIden)]
enum ErasureJournalMark {
    Id,
    Mark,
    Table,
}

#[derive(Clone, Copy, DeriveIden)]
enum ErasureTombstones {
    EntryId,
    Table,
}

#[derive(Clone, Copy, DeriveIden)]
enum PurgeRows {
    Table,
    TombstoneId,
}

#[derive(Clone, Copy, DeriveIden)]
enum ScopeKeys {
    ScopeId,
    ScopeKind,
    Table,
}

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

fn configure_s3_journal(
    config: &mut ServerConfig,
    service: &TestObjectStore,
    journal_bucket: &str,
) {
    config.storage.blob_store = BlobStoreKind::S3;
    config.storage.s3.bucket = Some(service.bucket().to_owned());
    config.storage.s3.journal_bucket = Some(journal_bucket.to_owned());
    config.storage.s3.endpoint = Some(service.endpoint().to_owned());
    config.storage.s3.region = Some(service.region().to_owned());
    config.storage.s3.access_key_id = Some(service.access_key_id().to_owned().into());
    config.storage.s3.secret_access_key = Some(service.secret_access_key().to_owned().into());
}

async fn erase_and_journal(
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
    record
}

async fn assert_erasure_restored(config: &ServerConfig, database: &Database, scope: Scope) {
    let tombstones = covering_tombstones(database.connection(), &[scope])
        .await
        .unwrap();
    assert_eq!(tombstones.len(), 1);
    assert_eq!(tombstones[0].scope, scope);
    let keys = StorageScopeKeys::new(
        database.clone(),
        default_key_provider(&config.storage),
        Arc::new(SystemClock),
    );
    let chain = ScopeChain::new(vec![scope]).unwrap();
    assert!(matches!(
        keys.for_read(&chain).await,
        Err(StorageError::ScopeErased(erased)) if erased == scope
    ));
}

async fn lose_erasure(database: &Database, record: &ErasureRecord, scope: Scope) {
    database
        .write(async |tx| {
            tx.execute(Query::delete().from_table(PurgeRows::Table).and_where(
                Expr::col(PurgeRows::TombstoneId).is_in(record.tombstone_ids.iter().copied()),
            ))
            .await?;
            tx.execute(
                Query::delete()
                    .from_table(ErasureTombstones::Table)
                    .and_where(Expr::col(ErasureTombstones::EntryId).eq(record.entry_id)),
            )
            .await?;
            tx.execute(
                Query::delete()
                    .from_table(ErasureEntries::Table)
                    .and_where(Expr::col(ErasureEntries::Id).eq(record.entry_id)),
            )
            .await?;
            tx.execute(
                Query::delete()
                    .from_table(ScopeKeys::Table)
                    .and_where(Expr::col(ScopeKeys::ScopeKind).eq(TENANT_SCOPE_KIND))
                    .and_where(Expr::col(ScopeKeys::ScopeId).eq(scope.id)),
            )
            .await?;
            Ok::<_, DbErr>(())
        })
        .await
        .unwrap();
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

async fn set_journal_mark(database: &Database, time: SystemTime) {
    let mark = DateTimeWithTimeZone::from(DateTimeUtc::from(time));
    database
        .write(async |tx| {
            tx.execute(
                Query::update()
                    .table(ErasureJournalMark::Table)
                    .value(ErasureJournalMark::Mark, mark)
                    .and_where(Expr::col(ErasureJournalMark::Id).eq(true)),
            )
            .await
        })
        .await
        .unwrap();
}
