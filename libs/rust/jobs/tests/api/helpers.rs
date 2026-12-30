use std::env;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use anyhow::Result;
use futures_util::future::BoxFuture;
use lorebay_database::{Backend, Database, DatabaseOptions};
use lorebay_jobs::{
    InProcessLeases, Job, JobContext, JobLeases, PostgresLeases, ProcessRole, RunMode,
    RunnerSettings, every, migrations,
};
use lorebay_testkit::database::{PostgresDatabase, PostgresTemplate, SqliteFile, SqliteTemplate};
use lorebay_types::Secret;
use sea_orm::DatabaseConnection;
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use tokio::time::error::Elapsed;
use tokio::time::{sleep, timeout};

pub struct TestDatabase {
    pub database: Database,
    pub admin: DatabaseConnection,
    pub url: Secret<String>,
    _guard: DatabaseGuard,
}

impl TestDatabase {
    pub fn leases_for_two_processes(&self) -> (Arc<dyn JobLeases>, Arc<dyn JobLeases>) {
        match backend() {
            Backend::Postgres => (
                Arc::new(PostgresLeases::new(self.url.clone())),
                Arc::new(PostgresLeases::new(self.url.clone())),
            ),
            Backend::Sqlite => {
                let leases: Arc<dyn JobLeases> = Arc::new(InProcessLeases::default());
                (Arc::clone(&leases), leases)
            }
        }
    }

    pub fn settings(&self, leases: Arc<dyn JobLeases>) -> RunnerSettings {
        RunnerSettings::builder()
            .parts(Arc::default())
            .database(self.database.clone())
            .leases(leases)
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

pub struct CountingJob {
    pub key: String,
    pub mode: RunMode,
    pub role: ProcessRole,
    pub running: Arc<AtomicUsize>,
    pub max_running: Arc<AtomicUsize>,
    pub runs: Arc<AtomicUsize>,
}

impl CountingJob {
    pub fn new(key: impl Into<String>, mode: RunMode) -> Self {
        Self {
            key: key.into(),
            mode,
            role: ProcessRole::Work,
            running: Arc::default(),
            max_running: Arc::default(),
            runs: Arc::default(),
        }
    }

    pub fn enter(&self) -> impl Drop + use<'_> {
        let running = self.running.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_running.fetch_max(running, Ordering::SeqCst);
        RunningGuard(&self.running)
    }

    pub fn active(&self) -> usize {
        self.running.load(Ordering::SeqCst)
    }
}

impl Job for CountingJob {
    fn key(&self) -> &str {
        &self.key
    }

    fn role(&self) -> ProcessRole {
        self.role
    }

    fn mode(&self) -> RunMode {
        self.mode
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let _guard = self.enter();
            let tick_context = context.clone();
            let runs = self.runs.clone();
            every(context, Duration::from_millis(50), async move || {
                let tick_context = tick_context.clone();
                let runs = runs.clone();
                tick_context
                    .step(async move { runs.fetch_add(1, Ordering::SeqCst) })
                    .await;
                Ok(())
            })
            .await
        })
    }
}

/// Reads `LOREBAY_TEST_DATABASE` once; anything but `postgres` runs on SQLite.
pub fn backend() -> Backend {
    static BACKEND: OnceLock<Backend> = OnceLock::new();
    *BACKEND.get_or_init(|| match env::var("LOREBAY_TEST_DATABASE").as_deref() {
        Ok("postgres") => Backend::Postgres,
        _ => Backend::Sqlite,
    })
}

pub async fn test_database() -> Result<TestDatabase> {
    static POSTGRES: PostgresTemplate = PostgresTemplate::new();
    static SQLITE: SqliteTemplate = SqliteTemplate::new();
    let (url, guard) = match backend() {
        Backend::Postgres => {
            let database = POSTGRES.copy(migrate_schema).await?;
            (
                database.url(),
                DatabaseGuard::Postgres {
                    _database: database,
                },
            )
        }
        Backend::Sqlite => {
            let file = SQLITE
                .copy(async |path| migrate_schema(&format!("sqlite://{}", path.display())).await)
                .await?;
            (
                format!("sqlite://{}", file.path().display()),
                DatabaseGuard::Sqlite { _file: file },
            )
        }
    };
    let url = Secret::from(url);
    let options = DatabaseOptions::from_url(url.clone())?;
    let admin = options.connect_for_migrations().await?;
    let database = Database::connect(&options).await?;
    Ok(TestDatabase {
        database,
        admin,
        url,
        _guard: guard,
    })
}

async fn migrate_schema(url: &str) -> Result<()> {
    let options = DatabaseOptions::from_url(Secret::from(url.to_owned()))?;
    let admin = options.connect_for_migrations().await?;
    let migrated = Migrator::up(&admin, None).await;
    admin.close().await?;
    migrated?;
    Ok(())
}

pub async fn eventually(limit: Duration, condition: impl Fn() -> bool) -> Result<(), Elapsed> {
    timeout(limit, async {
        while !condition() {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
}

enum DatabaseGuard {
    Postgres { _database: PostgresDatabase },
    Sqlite { _file: SqliteFile },
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        migrations()
    }
}

struct RunningGuard<'a>(&'a AtomicUsize);

impl Drop for RunningGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}
