use std::any::Any;
use std::collections::BTreeMap;
use std::env;
use std::panic::{AssertUnwindSafe, resume_unwind};
use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use anyhow::{Result, bail};
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, FutureExt};
use futures_util::poll;
use lorebay_core::{
    Applied, ChangeConsumer, Event, EventError, EventLog, EventRetentionJob, EventScopes,
    EventWake, HandlerVersion, LogConsumerJob, LogHandler, Position, Settings, Start, read_events,
    register_positions,
};
use lorebay_database::{Backend, Database, DatabaseOptions, WriteError};
use lorebay_jobs::{
    InProcessLeases, Job, JobContext, JobLeases, JobRunner, LeaseKey, PostgresLeases, ProcessRole,
    RunMode, RunnerSettings, RunningJobs,
};
use lorebay_testkit::database::{PostgresDatabase, SqliteFile, postgres, sqlite};
use lorebay_types::{Clock, Parts, Secret, SystemClock};
use sea_orm::sea_query::{Alias, ColumnDef, Expr, ExprTrait, Order, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr};
use sea_orm_migration::{MigrationTrait, MigratorTrait, async_trait};
use tokio::sync::Notify;
use tokio::sync::mpsc::UnboundedSender;
use tokio::time::{sleep, timeout};
use uuid::{NoContext, Timestamp, Uuid};

pub const RECOVERY_WAIT: Duration = Duration::from_secs(8);
pub const WAIT: Duration = Duration::from_secs(60);
pub const KIND: &str = "task.created";

pub type Scope = (Uuid, Option<Uuid>);

pub struct EventsDatabase {
    pub database: Database,
    pub leases: Arc<dyn JobLeases>,
    options: DatabaseOptions,
    _guard: Guard,
}

impl EventsDatabase {
    pub async fn connect(&self) -> Result<Database> {
        Ok(Database::connect(&self.options).await?)
    }

    pub async fn effects(&self, observer: &str) -> Result<Vec<Effect>, DbErr> {
        let connection = self.database.connection();
        let query = Query::select()
            .columns(["event_id", "xid", "seq", "recipient_id", "occurred_at"].map(Alias::new))
            .from(Alias::new("recorded_effect"))
            .and_where(Expr::col(Alias::new("observer")).eq(observer))
            .order_by(Alias::new("ordinal"), Order::Asc)
            .to_owned();
        let rows = connection.query_all(&query).await?;
        rows.iter()
            .map(|row| {
                Ok(Effect {
                    event_id: row.try_get("", "event_id")?,
                    position: Position {
                        xid: row.try_get("", "xid")?,
                        seq: row.try_get("", "seq")?,
                    },
                    recipient_id: row.try_get("", "recipient_id")?,
                    occurred_at: row.try_get("", "occurred_at")?,
                })
            })
            .collect()
    }

    pub async fn drain_outbox(&self) -> Result<u64, WriteError<DbErr>> {
        drain_outbox(&self.database).await
    }

    pub async fn outbox_is_empty(&self) -> Result<bool, DbErr> {
        let query = Query::select()
            .column(Alias::new("key"))
            .from(Alias::new("fixture_outbox"))
            .limit(1)
            .to_owned();
        Ok(self
            .database
            .connection()
            .query_one(&query)
            .await?
            .is_none())
    }

    pub async fn has_outbox_key(&self, key: Uuid) -> Result<bool, DbErr> {
        let query = Query::select()
            .column(Alias::new("key"))
            .from(Alias::new("fixture_outbox"))
            .and_where(Expr::col(Alias::new("key")).eq(key))
            .limit(1)
            .to_owned();
        Ok(self
            .database
            .connection()
            .query_one(&query)
            .await?
            .is_some())
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Effect {
    pub event_id: Uuid,
    pub position: Position,
    pub recipient_id: Option<Uuid>,
    pub occurred_at: String,
}

type ApplyFailure = dyn Fn(&Event) -> Result<()> + Send + Sync;
type ReadCheck =
    dyn for<'a> Fn(&'a Database, &'a [Event]) -> BoxFuture<'a, Result<()>> + Send + Sync;
type WriteCheck = dyn for<'a> Fn(&'a DatabaseTransaction, &'a Event, Option<Uuid>) -> BoxFuture<'a, Result<()>>
    + Send
    + Sync;

pub struct Recorder {
    pub name: &'static str,
    pub observer: &'static str,
    pub lease_key: LeaseKey,
    pub version: HandlerVersion,
    pub kinds: BTreeMap<String, Vec<i16>>,
    pub backfill: bool,
    pub check_read: Option<Arc<ReadCheck>>,
    pub check_write: Option<Arc<WriteCheck>>,
    pub deliveries: Option<UnboundedSender<Event>>,
    pub fail_in_write: AtomicBool,
    pub check_apply: Arc<ApplyFailure>,
    pub outbox: bool,
    pub pause: Option<Arc<CommitPause>>,
    pub read_pause: Option<Arc<CommitPause>>,
    pub skip_after: Option<Duration>,
    pub resyncs: Option<UnboundedSender<Vec<Scope>>>,
    pub cursors: Option<UnboundedSender<Option<Uuid>>>,
}

impl Recorder {
    pub fn new(name: &'static str, lease_key: i32) -> Self {
        Self {
            name,
            observer: name,
            lease_key: LeaseKey::new(lease_key),
            version: HandlerVersion::builder().library(1).build(),
            kinds: BTreeMap::from([(KIND.to_owned(), vec![1])]),
            backfill: false,
            check_read: None,
            check_write: None,
            deliveries: None,
            fail_in_write: AtomicBool::new(false),
            check_apply: Arc::new(|_| Ok(())),
            outbox: false,
            pause: None,
            read_pause: None,
            skip_after: None,
            resyncs: None,
            cursors: None,
        }
    }
}

impl ChangeConsumer for Recorder {
    fn name(&self) -> &str {
        self.name
    }

    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            for event in events {
                record_effect(transaction, "in_write", event, None).await?;
                if let Some(deliveries) = &self.deliveries {
                    deliveries.send(event.clone())?;
                }
            }
            if self.fail_in_write.load(Ordering::SeqCst) {
                bail!("in-write failure");
            }
            Ok(())
        })
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for Recorder {
    fn handler_version(&self) -> HandlerVersion {
        self.version
    }

    fn lease_key(&self) -> LeaseKey {
        self.lease_key
    }

    fn start(&self) -> Start {
        if self.backfill {
            Start::Backfill
        } else {
            Start::Head
        }
    }

    fn versions(&self, kind: &str) -> Option<&[i16]> {
        self.kinds.get(kind).map(Vec::as_slice)
    }

    fn read<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        Box::pin(async move {
            if let Some(pause) = &self.read_pause {
                pause.hold_first().await;
            }
            if let Some(check) = &self.check_read {
                check(database, events).await?;
            }
            Ok(Parts::default())
        })
    }

    fn apply<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        event: &'a Event,
        _read: &'a Parts,
        after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            if let Some(cursors) = &self.cursors {
                let _ = cursors.send(after);
            }
            (self.check_apply)(event)?;
            if let Some(check) = &self.check_write {
                check(transaction, event, after).await?;
            }
            let mut remaining = event
                .recipients
                .iter()
                .copied()
                .filter(|id| Some(*id) > after);
            let recipient = remaining.next();
            record_effect(transaction, self.observer, event, recipient).await?;
            if self.outbox {
                enqueue_outbox(transaction, event.id).await?;
            }
            match (recipient, remaining.next()) {
                (Some(last_recipient), Some(_)) => Ok(Applied::Part { last_recipient }),
                _ => Ok(Applied::Done),
            }
        })
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let Some(pause) = &self.pause {
                let first = pause.hold_first().await;
                pause.publication_result(first)?;
            }
            if self.outbox {
                drain_outbox(database).await?;
            }
            Ok(())
        })
    }

    fn resync<'a>(
        &'a self,
        _database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let Some(pause) = &self.pause
                && pause.entered.load(Ordering::Relaxed)
            {
                pause.resync_result()?;
            }
            if let Some(resyncs) = &self.resyncs {
                let scopes = events
                    .iter()
                    .filter_map(|event| event.tenant_id.map(|tenant| (tenant, event.refs.space_id)))
                    .collect();
                resyncs.send(scopes)?;
            }
            Ok(())
        })
    }

    fn skip_after(&self) -> Option<Duration> {
        self.skip_after
    }

    fn skipped<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        scopes: &'a EventScopes,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if !self.outbox {
                return Ok(());
            }
            match scopes {
                EventScopes::Named(scopes) => {
                    for (tenant, _) in scopes {
                        enqueue_outbox(transaction, *tenant).await?;
                    }
                }
                EventScopes::TooMany => enqueue_outbox(transaction, Uuid::nil()).await?,
            }
            Ok(())
        })
    }
}

pub enum CommitResult {
    Fail,
    FailFirst,
    Succeed,
}

pub struct CommitPause {
    entered: AtomicBool,
    reached: Notify,
    release: Notify,
    result: CommitResult,
    resync_allowed: AtomicBool,
    resync_failed: Notify,
}

impl CommitPause {
    pub fn new(result: CommitResult) -> Self {
        Self {
            entered: AtomicBool::new(false),
            reached: Notify::new(),
            release: Notify::new(),
            result,
            resync_allowed: AtomicBool::new(false),
            resync_failed: Notify::new(),
        }
    }

    pub async fn reached(&self) -> bool {
        timeout(WAIT, self.reached.notified()).await.is_ok()
    }

    pub fn release(&self) {
        self.release.notify_one();
    }

    pub async fn stop(&self, running: RunningJobs) {
        let mut stop = pin!(running.stop());
        let pending = poll!(stop.as_mut()).is_pending();
        self.release.notify_one();
        if pending {
            assert!(
                timeout(WAIT, stop).await.is_ok(),
                "shutdown joins the runner after releasing the callback"
            );
        }
    }

    pub async fn resync_failed(&self) -> bool {
        timeout(RECOVERY_WAIT, self.resync_failed.notified())
            .await
            .is_ok()
    }

    pub fn allow_resync(&self) {
        self.resync_allowed.store(true, Ordering::Relaxed);
    }

    async fn hold_first(&self) -> bool {
        let first = !self.entered.swap(true, Ordering::Relaxed);
        if first {
            self.reached.notify_one();
            self.release.notified().await;
        }
        first
    }

    fn publication_result(&self, first: bool) -> Result<()> {
        if matches!(self.result, CommitResult::Fail)
            || (first && matches!(self.result, CommitResult::FailFirst))
        {
            bail!("publication interrupted");
        }
        Ok(())
    }

    fn resync_result(&self) -> Result<()> {
        if !matches!(self.result, CommitResult::Succeed)
            && !self.resync_allowed.load(Ordering::Relaxed)
        {
            self.resync_failed.notify_one();
            bail!("resync interrupted");
        }
        Ok(())
    }
}

pub async fn on_both_backends(scenario: impl AsyncFn(&EventsDatabase)) {
    let selected = env::var("LOREBAY_TEST_DATABASE");
    let sqlite_failure = if selected.as_deref() == Ok("postgres") {
        None
    } else {
        exercise(Backend::Sqlite, &scenario).await
    };
    let postgres_failure = if selected.as_deref() == Ok("sqlite") {
        None
    } else {
        exercise(Backend::Postgres, &scenario).await
    };
    if let Some(failure) = sqlite_failure.or(postgres_failure) {
        resume_unwind(failure);
    }
}

pub fn event(kind: &str, occurred_at: DateTime<Utc>) -> Event {
    Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation("CreateTask")
        .occurred_at(occurred_at)
        .tenant_id(Uuid::from_u128(1))
        .build()
}

/// An event waiting since `at`: a skip reads the age from the ID.
pub fn backlog_event(kind: &str, at: DateTime<Utc>) -> Event {
    let seconds = at.timestamp().unsigned_abs();
    let time = Timestamp::from_unix(NoContext, seconds, at.timestamp_subsec_nanos());
    let mut waiting = event(kind, at);
    waiting.id = Uuid::new_v7(time);
    waiting
}

pub async fn append(
    database: &Database,
    log: &EventLog,
    events: &[Event],
) -> Result<(), WriteError<EventError>> {
    database
        .write(async |tx| log.append(tx, events).await)
        .await
}

pub async fn await_committed_events(db: &EventsDatabase, expected: &[Uuid]) {
    // A write on another database of the same PostgreSQL server can hold back this prefix.
    assert!(
        eventually(WAIT, async || {
            read_events(
                db.database.connection(),
                Position::START,
                expected.len() as u64 + 1,
            )
            .await
            .is_ok_and(|events| {
                events
                    .iter()
                    .map(|event| event.id)
                    .eq(expected.iter().copied())
            })
        })
        .await,
        "the fixture's appended history is visible in the committed log"
    );
}

pub async fn enqueue_outbox(transaction: &DatabaseTransaction, key: Uuid) -> Result<()> {
    let query = Query::insert()
        .into_table(Alias::new("fixture_outbox"))
        .columns([Alias::new("key")])
        .values([key.into()])?
        .to_owned();
    transaction.execute(&query).await?;
    Ok(())
}

pub async fn register(db: &EventsDatabase, consumer: Arc<Recorder>) {
    register_positions(&db.database, &[consumer]).await.unwrap();
}

pub async fn run(db: &EventsDatabase, consumer: Arc<Recorder>) -> RunningJobs {
    register(db, consumer.clone()).await;
    start(db, consumer).await
}

pub async fn start(db: &EventsDatabase, consumer: Arc<Recorder>) -> RunningJobs {
    run_job(db, log_job(consumer)).await
}

pub async fn start_at(
    db: &EventsDatabase,
    consumer: Arc<Recorder>,
    now: DateTime<Utc>,
) -> RunningJobs {
    let job = LogConsumerJob::new(
        consumer,
        EventWake::default(),
        Arc::new(FixedClock(now.into())),
    )
    .unwrap();
    run_job(db, Arc::new(job)).await
}

pub async fn start_observed_at(
    db: &EventsDatabase,
    consumer: Arc<Recorder>,
    now: DateTime<Utc>,
) -> (RunningJobs, Arc<Notify>) {
    let job = LogConsumerJob::new(
        consumer,
        EventWake::default(),
        Arc::new(FixedClock(now.into())),
    )
    .unwrap();
    let finished = Arc::new(Notify::new());
    let job = Arc::new(ObservedJob {
        job: Arc::new(job),
        finished: finished.clone(),
    });
    (run_job(db, job).await, finished)
}

pub async fn start_observed(
    db: &EventsDatabase,
    consumer: Arc<Recorder>,
) -> (RunningJobs, Arc<Notify>) {
    start_observed_with(db, consumer, db.leases.clone()).await
}

pub async fn start_observed_with(
    db: &EventsDatabase,
    consumer: Arc<Recorder>,
    leases: Arc<dyn JobLeases>,
) -> (RunningJobs, Arc<Notify>) {
    let finished = Arc::new(Notify::new());
    let job = Arc::new(ObservedJob {
        job: log_job(consumer),
        finished: finished.clone(),
    });
    let settings = Settings::default();
    (run_job_with(db, job, leases, settings).await, finished)
}

pub async fn run_job(db: &EventsDatabase, job: Arc<dyn Job>) -> RunningJobs {
    run_job_with(db, job, db.leases.clone(), Settings::default()).await
}

pub async fn start_retention_keeping(db: &EventsDatabase, kept: Duration) -> RunningJobs {
    let mut settings = Settings::default();
    settings.changes_kept = kept;
    let job = EventRetentionJob::new(Arc::new(SystemClock));
    run_job_with(db, Arc::new(job), db.leases.clone(), settings).await
}

pub async fn start_retention_at(db: &EventsDatabase, now: DateTime<Utc>) -> RunningJobs {
    let job = EventRetentionJob::new(Arc::new(FixedClock(now.into())));
    run_job(db, Arc::new(job)).await
}

async fn run_job_with(
    db: &EventsDatabase,
    job: Arc<dyn Job>,
    leases: Arc<dyn JobLeases>,
    settings: Settings,
) -> RunningJobs {
    let mut parts = Parts::default();
    parts.insert(settings);
    let runner = RunnerSettings::builder()
        .parts(Arc::new(parts))
        .database(db.database.clone())
        .leases(leases)
        .roles(vec![ProcessRole::Work])
        .build();
    JobRunner::start(runner, vec![job]).await.unwrap()
}

pub async fn eventually(limit: Duration, condition: impl AsyncFn() -> bool) -> bool {
    timeout(limit, async {
        while !condition().await {
            sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .is_ok()
}

pub async fn wait_effects(db: &EventsDatabase, observer: &str, count: usize) -> bool {
    eventually(WAIT, async || {
        db.effects(observer)
            .await
            .is_ok_and(|effects| effects.len() >= count)
    })
    .await
}

enum Guard {
    Postgres { _database: PostgresDatabase },
    Sqlite { _file: SqliteFile },
}

pub struct FixedClock(pub SystemTime);

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        self.0
    }
}

struct Migrator;

#[async_trait::async_trait]
impl MigratorTrait for Migrator {
    fn migrations() -> Vec<Box<dyn MigrationTrait>> {
        let mut list: Vec<_> = [
            lorebay_core::migrations(),
            lorebay_jobs::migrations(),
            lorebay_storage::migrations(),
        ]
        .into_iter()
        .flatten()
        .collect();
        list.sort_by(|left, right| left.name().cmp(right.name()));
        list
    }
}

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

async fn exercise(
    backend: Backend,
    scenario: &impl AsyncFn(&EventsDatabase),
) -> Option<Box<dyn Any + Send>> {
    let database = open(backend).await.unwrap();
    let failure = AssertUnwindSafe(scenario(&database))
        .catch_unwind()
        .await
        .err();
    if let Guard::Postgres { _database: guard } = database._guard {
        drop(database.database);
        guard.remove().await.unwrap();
    }
    failure
}

async fn open(backend: Backend) -> Result<EventsDatabase> {
    let (url, guard) = match backend {
        Backend::Postgres => {
            let database = postgres().await?;
            (
                database.url(),
                Guard::Postgres {
                    _database: database,
                },
            )
        }
        Backend::Sqlite => {
            let file = sqlite()?;
            (
                format!("sqlite://{}", file.path().display()),
                Guard::Sqlite { _file: file },
            )
        }
    };
    let url = Secret::from(url);
    let options = DatabaseOptions::from_url(url.clone())?;
    let admin = options.connect_for_migrations().await?;
    Migrator::up(&admin, None).await?;
    create_tables(&admin).await?;
    admin.close().await?;
    let database = Database::connect(&options).await?;
    let leases: Arc<dyn JobLeases> = match backend {
        Backend::Postgres => Arc::new(PostgresLeases::new(url)),
        Backend::Sqlite => Arc::new(InProcessLeases::default()),
    };
    Ok(EventsDatabase {
        database,
        leases,
        options,
        _guard: guard,
    })
}

async fn create_tables(connection: &impl ConnectionTrait) -> Result<(), DbErr> {
    let effects = Table::create()
        .table(Alias::new("recorded_effect"))
        .col(
            ColumnDef::new(Alias::new("ordinal"))
                .integer()
                .not_null()
                .auto_increment()
                .primary_key(),
        )
        .col(ColumnDef::new(Alias::new("observer")).text().not_null())
        .col(ColumnDef::new(Alias::new("event_id")).uuid().not_null())
        .col(ColumnDef::new(Alias::new("xid")).big_integer().not_null())
        .col(ColumnDef::new(Alias::new("seq")).big_integer().not_null())
        .col(ColumnDef::new(Alias::new("recipient_id")).uuid().null())
        .col(ColumnDef::new(Alias::new("occurred_at")).text().not_null())
        .to_owned();
    connection.execute(&effects).await?;
    let outbox = Table::create()
        .table(Alias::new("fixture_outbox"))
        .col(ColumnDef::new(Alias::new("key")).uuid().not_null())
        .to_owned();
    connection.execute(&outbox).await?;
    Ok(())
}

async fn record_effect(
    transaction: &DatabaseTransaction,
    observer: &str,
    event: &Event,
    recipient_id: Option<Uuid>,
) -> Result<()> {
    let query = Query::insert()
        .into_table(Alias::new("recorded_effect"))
        .columns(
            [
                "observer",
                "event_id",
                "xid",
                "seq",
                "recipient_id",
                "occurred_at",
            ]
            .map(Alias::new),
        )
        .values([
            observer.into(),
            event.id.into(),
            event.position.xid.into(),
            event.position.seq.into(),
            recipient_id.into(),
            event.occurred_at.to_rfc3339().into(),
        ])?
        .to_owned();
    transaction.execute(&query).await?;
    Ok(())
}

async fn drain_outbox(database: &Database) -> Result<u64, WriteError<DbErr>> {
    database
        .write(async |transaction| {
            let query = Query::delete()
                .from_table(Alias::new("fixture_outbox"))
                .to_owned();
            Ok(transaction.execute(&query).await?.rows_affected())
        })
        .await
}

fn log_job(consumer: Arc<Recorder>) -> Arc<dyn Job> {
    Arc::new(LogConsumerJob::new(consumer, EventWake::default(), Arc::new(SystemClock)).unwrap())
}
