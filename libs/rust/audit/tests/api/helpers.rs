use std::collections::HashSet;
use std::env;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use anyhow::Result;
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, ready};
use lorebay_audit::AuditGate;
use lorebay_core::{ChangeConsumer, Event, EventLog, EventWake, LogConsumerJob};
use lorebay_database::{Backend, Database, DatabaseOptions, HostMigrations, migrate};
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, PostgresLeases, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use lorebay_types::{Clock, Secret};
use sea_orm::DatabaseExecutor;
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use tokio::time::error::Elapsed;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

pub const WAIT: Duration = Duration::from_secs(60);

pub struct FixedGate(pub HashSet<Uuid>);

pub struct TestDatabase {
    pub database: Database,
    pub options: DatabaseOptions,
    leases: Arc<dyn JobLeases>,
    _guard: DatabaseGuard,
}

impl AuditGate for FixedGate {
    fn records<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        _at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(ready(Ok(self.0.contains(&tenant_id))))
    }
}

impl TestDatabase {
    pub async fn run(
        &self,
        consumer: Arc<dyn ChangeConsumer>,
        wake: EventWake,
        now: DateTime<Utc>,
    ) -> Result<RunningJobs> {
        let job = log_job(consumer, wake, now)?;
        Ok(JobRunner::start(self.runner_settings(), vec![Arc::new(job)]).await?)
    }

    pub fn runner_settings(&self) -> RunnerSettings {
        RunnerSettings::builder()
            .database(self.database.clone())
            .leases(self.leases.clone())
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

pub async fn append(database: &Database, wake: EventWake, events: &[Event]) -> Result<()> {
    let log = EventLog::new(Vec::new(), wake);
    Ok(database
        .write(async |transaction| log.append(transaction, events).await)
        .await?)
}

pub fn backend() -> Backend {
    static BACKEND: OnceLock<Backend> = OnceLock::new();
    *BACKEND.get_or_init(|| match env::var("LOREBAY_TEST_DATABASE").as_deref() {
        Ok("postgres") => Backend::Postgres,
        _ => Backend::Sqlite,
    })
}

pub fn event(kind: &str, operation: &str, tenant: Option<Uuid>, at: DateTime<Utc>) -> Event {
    Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation(operation)
        .occurred_at(at)
        .tenant_id(tenant)
        .account_id(tenant.is_none().then(Uuid::now_v7))
        .build()
}

pub async fn eventually(
    limit: Duration,
    mut condition: impl AsyncFnMut() -> bool,
) -> Result<(), Elapsed> {
    timeout(limit, async {
        while !condition().await {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
}

pub fn log_job(
    consumer: Arc<dyn ChangeConsumer>,
    wake: EventWake,
    now: DateTime<Utc>,
) -> Result<LogConsumerJob> {
    Ok(LogConsumerJob::new(
        consumer,
        wake,
        Arc::new(FixedClock(now.into())),
    )?)
}

pub async fn test_database() -> Result<TestDatabase> {
    let (url, guard) = match backend() {
        Backend::Postgres => {
            let database = postgres().await?;
            (
                database.url(),
                DatabaseGuard::Postgres {
                    _database: database,
                },
            )
        }
        Backend::Sqlite => {
            let file = sqlite()?;
            (
                format!("sqlite://{}", file.path().display()),
                DatabaseGuard::Sqlite { _file: file },
            )
        }
    };
    let url = Secret::from(url);
    let options = DatabaseOptions::from_url(url.clone())?;
    let admin = options.connect_for_migrations().await?;
    migrate(&admin, Migrator, HostMigrations::default()).await?;
    admin.close().await?;
    let database = Database::connect(&options).await?;
    let leases: Arc<dyn JobLeases> = match backend() {
        Backend::Postgres => Arc::new(PostgresLeases::new(url)),
        Backend::Sqlite => Arc::new(InProcessLeases::default()),
    };
    Ok(TestDatabase {
        database,
        options,
        leases,
        _guard: guard,
    })
}

enum DatabaseGuard {
    Postgres { _database: PostgresDatabase },
    Sqlite { _file: SqliteFile },
}

struct FixedClock(SystemTime);

struct Migrator;

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        self.0
    }
}

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        [
            lorebay_core::migrations(),
            lorebay_jobs::migrations(),
            lorebay_storage::migrations(),
            lorebay_audit::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}
