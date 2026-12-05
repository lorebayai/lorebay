use std::env;
use std::mem::take;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, ready};
use jiff::tz::TimeZone;
use lorebay_core::{
    ChangeConsumer, Event, EventLog, EventWake, Hint, LiveMessage, register_positions,
};
use lorebay_database::{Database, DatabaseOptions, HostMigrations, migrate};
use lorebay_jobs::{InProcessLeases, JobLeases, PostgresLeases, ProcessRole, RunnerSettings};
use lorebay_notifications::RenderContext;
use lorebay_testkit::database::{PostgresDatabase, postgres, sqlite};
use lorebay_types::{Secret, Surface};
use sea_orm::DatabaseTransaction;
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use serde_json::{Map, Value};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

pub(super) const AT: &str = "2026-12-04T09:02:00Z";
pub(super) const WAIT: Duration = Duration::from_secs(30);
pub(super) const WEB_BASE: &str = "https://lorebay.example.com";

pub(super) struct TestDatabase {
    pub database: Database,
    leases: Arc<dyn JobLeases>,
}

impl TestDatabase {
    pub async fn register(&self, consumer: Arc<dyn ChangeConsumer>) -> Result<()> {
        Ok(register_positions(&self.database, from_ref(&consumer)).await?)
    }

    pub fn runner_settings(&self) -> RunnerSettings {
        RunnerSettings::builder()
            .database(self.database.clone())
            .leases(self.leases.clone())
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

pub(super) async fn with_database(
    scenario: impl AsyncFnOnce(&TestDatabase) -> Result<()>,
) -> Result<()> {
    if env::var("LOREBAY_TEST_DATABASE").as_deref() == Ok("postgres") {
        let guard = postgres().await?;
        let db = open_postgres(&guard).await?;
        let outcome = scenario(&db).await;
        drop(db);
        guard.remove().await?;
        outcome
    } else {
        let guard = sqlite()?;
        let url = Secret::from(format!("sqlite://{}", guard.path().display()));
        let db = open(url, Arc::new(InProcessLeases::default())).await?;
        scenario(&db).await
    }
}

pub(super) async fn append_positioned(database: &Database, events: &[Event]) -> Result<Vec<Event>> {
    let capture = Arc::new(AppendedEvents::default());
    let log = EventLog::new(vec![capture.clone()], EventWake::default());
    database
        .write(async |tx| log.append(tx, events).await)
        .await?;
    let mut assigned = capture
        .0
        .lock()
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    Ok(take(&mut *assigned))
}

pub(super) async fn append(database: &Database, events: &[Event]) -> Result<()> {
    let log = EventLog::new(Vec::new(), EventWake::default());
    database
        .write(async |tx| log.append(tx, events).await)
        .await?;
    Ok(())
}

pub(super) fn released(
    keys: &'static [&'static str],
) -> Arc<dyn Fn(Surface) -> bool + Send + Sync> {
    Arc::new(move |surface| keys.contains(&surface.0))
}

pub(super) async fn until<T>(mut observe: impl AsyncFnMut() -> Result<Option<T>>) -> Result<T> {
    timeout(WAIT, async {
        loop {
            if let Some(value) = observe().await? {
                return Ok(value);
            }
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("the notification scenario did not reach observable progress")?
}

pub(super) fn take_hints(message: LiveMessage) -> Result<Vec<Hint>> {
    match message {
        LiveMessage::Hints(hints) => Ok(hints),
        other => anyhow::bail!("expected scoped hints, got {other:?}"),
    }
}

pub(super) fn moment(kind: &str, operation: &str, metadata: Map<String, Value>) -> Result<Event> {
    Ok(Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation(operation)
        .occurred_at(AT.parse::<DateTime<Utc>>()?)
        .metadata(metadata)
        .build())
}

pub(super) fn render_context() -> Result<RenderContext> {
    Ok(RenderContext::builder()
        .zone(TimeZone::get("Europe/Berlin")?)
        .web_base(Some(Url::parse(WEB_BASE)?))
        .released(Arc::new(|_| false))
        .offers_email(false)
        .build())
}

#[derive(Default)]
struct AppendedEvents(Mutex<Vec<Event>>);

impl ChangeConsumer for AppendedEvents {
    fn name(&self) -> &str {
        "capture"
    }

    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        let result = self
            .0
            .lock()
            .map(|mut captured| captured.extend_from_slice(events))
            .map_err(|error| anyhow::anyhow!("{error}"));
        Box::pin(ready(result))
    }
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        [
            lorebay_core::migrations(),
            lorebay_jobs::migrations(),
            lorebay_live::migrations(),
            lorebay_notifications::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

async fn open_postgres(guard: &PostgresDatabase) -> Result<TestDatabase> {
    let url = Secret::from(guard.url());
    open(url.clone(), Arc::new(PostgresLeases::new(url))).await
}

async fn open(url: Secret<String>, leases: Arc<dyn JobLeases>) -> Result<TestDatabase> {
    let options = DatabaseOptions::from_url(url)?;
    let admin = options.connect_for_migrations().await?;
    migrate(&admin, Migrator, HostMigrations::default()).await?;
    admin.close().await?;
    let database = Database::connect(&options).await?;
    Ok(TestDatabase { database, leases })
}
