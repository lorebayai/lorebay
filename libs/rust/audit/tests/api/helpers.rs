use std::collections::{BTreeMap, HashMap, HashSet};
use std::env;
use std::slice::from_ref;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::{BoxFuture, ready};
use lorebay_audit::{AuditEntry, AuditGate, AuditQuery, AuditRetention, list_audit_entries};
use lorebay_core::{
    ChangeConsumer, Event, EventLog, EventRetentionJob, EventWake, FactsReader, LogConsumerJob,
    Position, moment_facts, read_events,
};
use lorebay_database::{Backend, Database, DatabaseOptions, HostMigrations, migrate};
use lorebay_jobs::{
    InProcessLeases, Job, JobContext, JobLeases, JobRunner, PostgresLeases, ProcessRole, RunMode,
    RunnerSettings, RunningJobs,
};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use lorebay_types::{Clock, Parts, Secret};
use sea_orm::DatabaseExecutor;
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use tokio::sync::Notify;
use tokio::time::error::Elapsed;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

pub const WAIT: Duration = Duration::from_secs(60);

pub struct FixedGate(pub HashSet<Uuid>);

pub struct TestDatabase {
    pub database: Database,
    pub options: DatabaseOptions,
    /// `history.audit_log` as retention runs with it.
    pub audit_kept: Duration,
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

    pub async fn run_observed(
        &self,
        consumer: Arc<dyn ChangeConsumer>,
        wake: EventWake,
        now: DateTime<Utc>,
    ) -> Result<(RunningJobs, Arc<Notify>)> {
        let finished = Arc::new(Notify::new());
        let job = ObservedJob {
            job: Arc::new(log_job(consumer, wake, now)?),
            finished: finished.clone(),
        };
        Ok((
            JobRunner::start(self.runner_settings(), vec![Arc::new(job)]).await?,
            finished,
        ))
    }

    pub fn runner_settings(&self) -> RunnerSettings {
        let mut parts = Parts::default();
        let mut settings = lorebay_core::Settings::default();
        settings.audit_kept = self.audit_kept;
        parts.insert(settings);
        RunnerSettings::builder()
            .parts(Arc::new(parts))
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

/// What an audit reader reads of `moment`'s names once its event is gone, a day before its entry
/// expires, failing unless retention releases them a day after. The gate records `witness_tenant`.
pub async fn audit_facts_through_retention(
    fixture: &TestDatabase,
    consumer: Arc<dyn ChangeConsumer>,
    wake: EventWake,
    moment: &Event,
    witness_tenant: Uuid,
) -> Result<HashMap<Uuid, BTreeMap<Uuid, String>>> {
    let tenant_id = moment
        .tenant_id
        .context("an audited moment names its tenant")?;
    let runner = fixture.run(consumer, wake.clone(), Utc::now()).await?;
    let passed = record_witnesses(fixture, wake, witness_tenant, moment.occurred_at).await;
    runner.stop().await;
    passed.context("the audit job records each witness appended after the moment")?;
    let reader = FactsReader::Audit { tenant_id };
    facts_past_event_and_entry(fixture, &reader, moment).await
}

pub fn harbor_names() -> BTreeMap<Uuid, String> {
    BTreeMap::from([(Uuid::now_v7(), "Harbor".to_owned())])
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
        audit_kept: AuditRetention::default().0,
        leases,
        _guard: guard,
    })
}

enum DatabaseGuard {
    Postgres { _database: PostgresDatabase },
    Sqlite { _file: SqliteFile },
}

struct FixedClock(SystemTime);

struct ObservedJob {
    job: Arc<dyn Job>,
    finished: Arc<Notify>,
}

impl Job for ObservedJob {
    fn key(&self) -> &str {
        self.job.key()
    }

    fn role(&self) -> ProcessRole {
        self.job.role()
    }

    fn mode(&self) -> RunMode {
        self.job.mode()
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let result = self.job.run(context).await;
            self.finished.notify_one();
            result
        })
    }
}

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

async fn facts_past_event_and_entry(
    fixture: &TestDatabase,
    reader: &FactsReader,
    moment: &Event,
) -> Result<HashMap<Uuid, BTreeMap<Uuid, String>>> {
    let connection = fixture.database.connection();
    let ids = from_ref(&moment.id);
    let expires = moment.occurred_at + TimeDelta::from_std(fixture.audit_kept)?;
    sweep_events_until(fixture, expires - TimeDelta::days(1), async || {
        read_events(connection, Position::START, 10)
            .await
            .is_ok_and(|events| events.iter().all(|event| event.id != moment.id))
    })
    .await
    .context("event retention deletes the moment's event once the audit job is past it")?;
    let kept = moment_facts(connection, reader, ids).await?;
    sweep_events_until(fixture, expires + TimeDelta::days(1), async || {
        moment_facts(connection, reader, ids)
            .await
            .is_ok_and(|facts| facts.is_empty())
    })
    .await
    .context("event retention releases the moment's names once its audit entry expires")?;
    Ok(kept)
}

async fn record_witnesses(
    fixture: &TestDatabase,
    wake: EventWake,
    tenant: Uuid,
    at: DateTime<Utc>,
) -> Result<()> {
    // The job saves a batch's published position, which retention reads, before the next batch,
    // so the second witness's entry proves the first witness's published position is saved.
    for _ in 0..2 {
        let witness = event("task.created", "CreateTask", Some(tenant), at);
        append(&fixture.database, wake.clone(), from_ref(&witness)).await?;
        eventually(WAIT, async || {
            tenant_audit_entries(fixture.database.connection(), tenant, u64::MAX)
                .await
                .is_ok_and(|entries| entries.iter().any(|entry| entry.event_id == witness.id))
        })
        .await?;
    }
    Ok(())
}

pub(super) async fn tenant_audit_entries(
    connection: &sea_orm::DatabaseConnection,
    tenant_id: Uuid,
    limit: u64,
) -> Result<Vec<AuditEntry>> {
    Ok(list_audit_entries(
        connection,
        &AuditQuery::builder()
            .tenant_id(tenant_id)
            .limit(limit)
            .build(),
    )
    .await?
    .items)
}

async fn sweep_events_until(
    fixture: &TestDatabase,
    at: DateTime<Utc>,
    reached: impl AsyncFnMut() -> bool,
) -> Result<()> {
    let job = EventRetentionJob::new(Arc::new(FixedClock(at.into())));
    let runner = JobRunner::start(fixture.runner_settings(), vec![Arc::new(job)]).await?;
    let swept = eventually(WAIT, reached).await;
    runner.stop().await;
    Ok(swept?)
}
