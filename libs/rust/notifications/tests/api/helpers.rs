use std::collections::{BTreeMap, VecDeque};
use std::env;
use std::mem::take;
use std::slice::from_ref;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, ready};
use jiff::tz::TimeZone;
use lorebay_core::{
    ChangeConsumer, Event, EventLog, EventWake, Hint, LiveMessage, keep_moment_facts,
    register_positions,
};
use lorebay_database::{Database, DatabaseOptions, HostMigrations, migrate};
use lorebay_jobs::{
    InProcessLeases, JobLeases, JobRunner, PostgresLeases, ProcessRole, RunnerSettings, RunningJobs,
};
use lorebay_notifications::{
    Channel, Delivery, DeliverySettings, DeliveryWorker, EmailClass, NoDigestSections, Notifier,
    NotifierCapabilities, RecipientDirectory, RenderContext, RenderedEmail, RequestFacts,
    TypeRegistry, UnsubscribeKeys,
};
use lorebay_testkit::database::{PostgresDatabase, postgres, sqlite};
use lorebay_types::{Clock, Secret, Surface};
use sea_orm::DatabaseTransaction;
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use serde_json::{Map, Value};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

pub(super) const AT: &str = "2026-12-04T09:02:00Z";
pub(super) const WAIT: Duration = Duration::from_secs(30);
pub(super) const WEB_BASE: &str = "https://lorebay.example.com";

pub(super) struct TestClock(Mutex<SystemTime>);

impl TestClock {
    pub fn new(now: DateTime<Utc>) -> Self {
        Self(Mutex::new(now.into()))
    }

    pub fn set(&self, now: DateTime<Utc>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = now.into();
    }
}

impl Clock for TestClock {
    fn now(&self) -> SystemTime {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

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
            .parts(Arc::default())
            .database(self.database.clone())
            .leases(self.leases.clone())
            .roles(vec![ProcessRole::Work])
            .build()
    }
}

pub(super) fn worker_settings(
    directory: impl RecipientDirectory + 'static,
    clock: Arc<TestClock>,
    notifier: Arc<dyn Notifier>,
    keys: Option<UnsubscribeKeys>,
) -> Result<DeliverySettings> {
    Ok(DeliverySettings::builder()
        .notifier(notifier)
        .directory(Arc::new(directory) as Arc<dyn RecipientDirectory>)
        .sections(Arc::new(NoDigestSections) as Arc<dyn lorebay_notifications::DigestSections>)
        .released(released(&[]))
        .web_base(Some("https://lorebay.example.com/team/".parse()?))
        .unsubscribe_keys(keys)
        .clock(clock as Arc<dyn Clock>)
        .build())
}

pub(super) async fn run_worker(
    db: &TestDatabase,
    registry: TypeRegistry,
    settings: DeliverySettings,
) -> Result<RunningJobs> {
    let worker = DeliveryWorker::new(Arc::new(registry), settings);
    Ok(JobRunner::start(db.runner_settings(), vec![Arc::new(worker)]).await?)
}

#[derive(Default)]
pub(super) struct CapturingNotifier {
    emails: Mutex<Vec<RenderedEmail>>,
    answers: Mutex<VecDeque<Delivery>>,
}

impl CapturingNotifier {
    pub fn answering(answers: impl IntoIterator<Item = Delivery>) -> Self {
        Self {
            answers: Mutex::new(answers.into_iter().collect()),
            ..Self::default()
        }
    }

    pub fn emails(&self) -> Vec<RenderedEmail> {
        self.emails
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Notifier for CapturingNotifier {
    fn capabilities(&self) -> NotifierCapabilities {
        NotifierCapabilities {
            channels: self.channels(),
            classes: vec![
                EmailClass::Activity,
                EmailClass::Security,
                EmailClass::Transactional,
            ],
        }
    }

    fn channels(&self) -> Vec<Channel> {
        vec![Channel::Email]
    }

    fn from(&self, _class: EmailClass) -> Option<&str> {
        Some("Lorebay <notices@example.test>")
    }

    fn deliver<'a>(&'a self, email: &'a RenderedEmail) -> BoxFuture<'a, Delivery> {
        self.emails
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(email.clone());
        Box::pin(ready(
            self.answers
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .pop_front()
                .unwrap_or(Delivery::Sent { message: None }),
        ))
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
    capture.take()
}

/// Keeps the moment's names in the write that appends it, before the append, as Core requires.
pub(super) async fn append_with_facts(
    database: &Database,
    event: &Event,
    names: &BTreeMap<Uuid, String>,
) -> Result<Vec<Event>> {
    let capture = Arc::new(AppendedEvents::default());
    let log = EventLog::new(vec![capture.clone()], EventWake::default());
    database
        .write(async |tx| {
            keep_moment_facts(tx, event, names).await?;
            log.append(tx, from_ref(event)).await
        })
        .await?;
    capture.take()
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

impl AppendedEvents {
    fn take(&self) -> Result<Vec<Event>> {
        let mut assigned = self.0.lock().map_err(|error| anyhow::anyhow!("{error}"))?;
        Ok(take(&mut *assigned))
    }
}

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
            lorebay_storage::migrations(),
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

pub(super) fn request_facts() -> Result<RequestFacts> {
    Ok(RequestFacts::builder()
        .asker_id(Uuid::from_u128(1_902))
        .provenance("Harbor, working for Ana")
        .target_key(Some("T-38".to_owned()))
        .target_title("Refunds batch 3")
        .words("Can the refund batch go out today?")
        .options(vec!["Yes".to_owned(), "No".to_owned()])
        .blocking_since(None)
        .waiting_since(AT.parse::<DateTime<Utc>>()?)
        .link(Url::parse("https://lorebay.example.com/team/r/k3x9")?)
        .has_chat(false)
        .passed_from(None)
        .build())
}
