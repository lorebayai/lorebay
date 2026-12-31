use std::env;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use std::time::{SystemTime, UNIX_EPOCH};

use bytes::Bytes;
use futures_util::{StreamExt, TryStreamExt, stream};
use lorebay_database::{Database as RuntimeDatabase, DatabaseOptions, HostMigrations, migrate};
use lorebay_storage::Settings as StorageSettings;
use lorebay_storage::{
    BlobStore, BlobStoreKind, ByteStream, Config, S3BlobStore, S3Config, StorageError,
    default_blob_store,
};
use lorebay_storage::{LocalKeyFile, Scope, ScopeChain, ScopeKind, migrations};
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteTemplate};
use lorebay_testkit::object_store::{TestObjectStore, object_store};
use lorebay_types::Clock;
use sea_orm::DatabaseConnection;
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use tempfile::{TempDir, tempdir};
use tokio::time::{Instant, sleep};
use uuid::Uuid;

pub const TIMEOUT: Duration = Duration::from_secs(20);

pub struct KeyDatabase {
    pub database: DatabaseConnection,
    pub runtime: RuntimeDatabase,
    pub directory: TempDir,
    postgres: Option<PostgresDatabase>,
}

pub struct Stores {
    pub local: Arc<dyn BlobStore>,
    pub s3: Arc<dyn BlobStore>,
    pub directory: TempDir,
    pub service: TestObjectStore,
}

impl Stores {
    pub async fn new(root: &str) -> Self {
        let (directory, local) = local_store(root).await;
        let service = object_store().await.unwrap();
        let s3 = S3Config::builder()
            .bucket(service.bucket().to_owned())
            .endpoint(service.endpoint().to_owned())
            .region(service.region().to_owned())
            .access_key_id(service.access_key_id().to_owned())
            .secret_access_key(service.secret_access_key().to_owned())
            .build();
        let config = Config::builder()
            .blob_store(BlobStoreKind::S3)
            .s3(s3)
            .build();
        let s3 = default_blob_store(&config, &StorageSettings::default())
            .await
            .unwrap();
        Self {
            local,
            s3,
            directory,
            service,
        }
    }

    pub fn both(&self) -> [(&str, &Arc<dyn BlobStore>); 2] {
        [("local", &self.local), ("s3", &self.s3)]
    }
}

pub async fn local_store(root: &str) -> (TempDir, Arc<dyn BlobStore>) {
    let directory = tempdir().unwrap();
    let config = Config::builder()
        .path(directory.path().to_path_buf())
        .root(root)
        .build();
    let store = default_blob_store(&config, &StorageSettings::default())
        .await
        .unwrap();
    (directory, store)
}

pub struct TestClock(Mutex<SystemTime>);

pub struct LogWriter(pub Arc<Mutex<Vec<u8>>>);

impl Write for LogWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl KeyDatabase {
    pub async fn new() -> Self {
        static POSTGRES: PostgresTemplate = PostgresTemplate::new();
        static SQLITE: SqliteTemplate = SqliteTemplate::new();
        let directory = tempdir().unwrap();
        let uses_postgres = env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres");
        let (postgres, url) = if uses_postgres {
            let postgres = POSTGRES.copy(migrate_schema).await.unwrap();
            let url = postgres.url().to_owned();
            (Some(postgres), url)
        } else {
            let path = directory.path().join("lorebay.sqlite3");
            SQLITE
                .copy_to(&path, async |template| {
                    migrate_schema(&format!("sqlite://{}", template.display())).await
                })
                .await
                .unwrap();
            (None, format!("sqlite://{}", path.display()))
        };
        let options = DatabaseOptions::from_url(url.into()).unwrap();
        let runtime = RuntimeDatabase::connect(&options).await.unwrap();
        Self {
            database: runtime.connection().clone(),
            runtime,
            directory,
            postgres,
        }
    }

    pub fn path(&self) -> PathBuf {
        self.directory.path().join("keys")
    }

    pub fn provider(&self) -> Arc<LocalKeyFile> {
        Arc::new(LocalKeyFile::new(Some(self.path())))
    }

    pub async fn close(self) {
        self.runtime.connection().clone().close().await.unwrap();
        if let Some(postgres) = self.postgres {
            postgres.remove().await.unwrap();
        }
    }
}

async fn migrate_schema(url: &str) -> anyhow::Result<()> {
    let options = DatabaseOptions::from_url(url.to_owned().into())?;
    let database = options.connect_for_migrations().await?;
    let migrated = migrate(&database, StorageMigrator, HostMigrations::default()).await;
    database.close().await?;
    migrated?;
    Ok(())
}

impl TestClock {
    pub fn at(time: SystemTime) -> Self {
        Self(Mutex::new(time))
    }

    pub fn set(&self, time: SystemTime) {
        *self.0.lock().unwrap() = time;
    }

    pub fn new() -> Self {
        Self(Mutex::new(UNIX_EPOCH + Duration::from_secs(1_800_000_000)))
    }

    pub fn advance(&self, duration: Duration) {
        *self.0.lock().unwrap() += duration;
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap()
    }
}

pub fn version_scopes() -> Vec<Scope> {
    [
        ScopeKind::Tenant,
        ScopeKind::Space,
        ScopeKind::File,
        ScopeKind::Version,
    ]
    .into_iter()
    .map(|kind| Scope {
        kind,
        id: Uuid::now_v7(),
    })
    .collect()
}

pub fn chain(scopes: &[Scope]) -> ScopeChain {
    ScopeChain::new(scopes.to_vec()).unwrap()
}

/// The S3 blob store on the test service's fresh bucket.
pub async fn store(service: &TestObjectStore) -> Arc<dyn BlobStore> {
    let config = S3Config::builder()
        .bucket(service.bucket().to_owned())
        .endpoint(service.endpoint().to_owned())
        .region(service.region().to_owned())
        .access_key_id(service.access_key_id().to_owned())
        .secret_access_key(service.secret_access_key().to_owned())
        .build();
    Arc::new(
        S3BlobStore::connect(&config, &StorageSettings::default())
            .await
            .unwrap(),
    )
}

pub async fn journal_store(
    service: &TestObjectStore,
    journal: Option<&str>,
    bucket: Option<&str>,
) -> Arc<S3BlobStore> {
    let config = S3Config {
        bucket: bucket.map(str::to_owned),
        journal_bucket: journal.map(str::to_owned),
        endpoint: Some(service.endpoint().to_owned()),
        region: Some(service.region().to_owned()),
        access_key_id: Some(service.access_key_id().to_owned().into()),
        secret_access_key: Some(service.secret_access_key().to_owned().into()),
    };
    Arc::new(
        S3BlobStore::connect(&config, &StorageSettings::default())
            .await
            .unwrap(),
    )
}

/// The S3 blob store on `bucket` at a fake endpoint.
pub async fn fake_store(endpoint: String, bucket: &str) -> S3BlobStore {
    let config = S3Config::builder()
        .bucket(bucket.to_owned())
        .endpoint(endpoint)
        .region(REGION.to_owned())
        .access_key_id(ACCESS_KEY_ID.to_owned())
        .secret_access_key(SECRET_ACCESS_KEY.to_owned())
        .build();
    S3BlobStore::connect(&config, &StorageSettings::default())
        .await
        .unwrap()
}

pub fn bytes_of(len: usize) -> Vec<u8> {
    (0..len).map(|index| (index % 251) as u8).collect()
}

pub async fn read_all(stream: ByteStream<'static>) -> Result<Vec<u8>, StorageError> {
    let chunks: Vec<Bytes> = stream.try_collect().await?;
    Ok(chunks.concat())
}

/// Streams `bytes` in chunks of `chunk_len`.
pub fn chunks(bytes: Vec<u8>, chunk_len: usize) -> ByteStream<'static> {
    let chunks: Vec<Result<Bytes, StorageError>> = bytes
        .chunks(chunk_len)
        .map(|chunk| Ok(Bytes::copy_from_slice(chunk)))
        .collect();
    stream::iter(chunks).boxed()
}

/// Polls `read` until `done` accepts its value, or the timeout passes, and returns the last value.
pub async fn poll_until<T>(read: impl AsyncFn() -> T, done: impl Fn(&T) -> bool) -> T {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let value = read().await;
        if done(&value) || Instant::now() > deadline {
            return value;
        }
        sleep(POLL).await;
    }
}

const ACCESS_KEY_ID: &str = "fake-access-key";
const POLL: Duration = Duration::from_millis(100);
const REGION: &str = "us-east-1";
const SECRET_ACCESS_KEY: &str = "fake-secret-key";

struct StorageMigrator;

#[async_trait::async_trait]
impl MigratorTrait for StorageMigrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        migrations()
            .into_iter()
            .chain(lorebay_jobs::migrations())
            .collect()
    }
}
