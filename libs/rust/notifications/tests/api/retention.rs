use std::collections::BTreeSet;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use lorebay_core::{
    Applied, Event, EventRetentionJob, Hint, LiveBus, LiveBusCapabilities, LiveMessage, LogHandler,
    Position, Presence, read_events,
};
use lorebay_database::{Database, RetentionRule};
use lorebay_jobs::{Job, JobContext, JobRunner, ProcessRole, RetentionJob, RunMode};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    EmailClass, EmailPace, EmailRule, InboxQuery, NotificationClass, NotificationConsumer,
    NotificationHistory, NotificationRetentionJob, TypeRegistry, core_types, list_deliveries,
    list_inbox, retention_rules,
};
use lorebay_types::SystemClock;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use tokio::sync::{Notify, mpsc};
use tokio::time::timeout;
use uuid::Uuid;

use super::delivery::{declaration, email_pipeline};
use super::helpers::{
    AT, TestClock, TestDatabase, WAIT, append, append_positioned, until, verbatim, with_database,
};
use super::pipeline::{Directory, account_event, commit_part, consumer, hints_for, run};

#[tokio::test]
async fn retention_keeps_event_intent_until_core_source_disappears() -> Result<()> {
    with_database(async |db| {
        let now = AT.parse::<DateTime<Utc>>()?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let account = Uuid::from_u128(2);
        let (marker, source) = aged_source(db, now).await?;
        let producer = retention_producer(now, bus.clone(), NotificationHistory::default())?;
        db.register(producer.clone()).await?;
        replay(&db.database, &producer, &source).await?;
        let owed = list_deliveries(db.database.connection(), account).await?;
        assert_eq!(owed.len(), 1);

        trim_through(db, now, marker).await?;
        assert!(
            source_exists(db, source.id).await?,
            "The Core consumer floor still protects this old event"
        );
        sweep(db, bus.clone(), now).await?;
        assert_eq!(
            list_deliveries(db.database.connection(), account).await?,
            owed,
            "An old intent remains a deduplication key while its source is live"
        );

        advance_floor(db, producer, &bus).await?;
        trim_through(db, now, source.id).await?;
        sweep(db, bus, now).await?;
        assert!(
            list_deliveries(db.database.connection(), account)
                .await?
                .is_empty(),
            "Actual source disappearance releases the delivery intent"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn retention_removes_aged_update_and_ended_code_hold() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let producer = consumer(core_types(), Directory::default(), bus.clone(), 0)?;
        db.register(producer.clone()).await?;
        let now = AT.parse::<DateTime<Utc>>()?;
        let mut late = account_event(1)?;
        late.occurred_at = now - TimeDelta::days(200);
        let (early_account, recent_account) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let mut stream = bus.subscribe().await?;
        append_positioned(database, &[late, account_event(2)?]).await?;
        let jobs = run(db, producer).await?;
        let created = hints_for(&mut stream, "inbox", 2).await;
        jobs.stop().await;
        assert_eq!(created?, BTreeSet::from([early_account, recent_account]));
        // A sweep can stop before the batch that starts a hold; a second one always starts it.
        sweep(db, bus.clone(), now).await?;
        sweep(db, bus.clone(), now).await?;
        assert_eq!(reserved_codes(db, early_account).await?, 1);

        sweep(db, bus, now + TimeDelta::days(91)).await?;

        let recent = inbox_query(recent_account, 1);
        assert!(list_inbox(database.connection(), &recent).await?.is_empty());
        assert_eq!(
            reserved_codes(db, early_account).await?,
            0,
            "an ended hold goes"
        );
        assert_eq!(
            reserved_codes(db, recent_account).await?,
            1,
            "a new hold stays"
        );
        Ok(())
    })
    .await
}

pub(super) async fn sweep_ages(db: &TestDatabase) -> Result<()> {
    let mut marker = account_event(999)?;
    marker.occurred_at = Utc::now() - TimeDelta::days(400);
    append(&db.database, from_ref(&marker)).await?;
    until(async || Ok(source_exists(db, marker.id).await?.then_some(()))).await?;

    let mut rules = retention_rules();
    // The marker is the only event in this fixture older than the final rule's cutoff.
    rules.push(
        RetentionRule::builder()
            .table("event")
            .age_column("occurred_at")
            .window(Duration::from_secs(300 * 86_400))
            .build(),
    );
    let (errors, mut failed) = mpsc::unbounded_channel();
    let job = ObservedSweep {
        job: RetentionJob::new(rules, Arc::new(SystemClock)),
        errors,
    };
    let jobs = JobRunner::start(db.runner_settings(), vec![Arc::new(job)]).await?;
    let swept = until(async || Ok((!source_exists(db, marker.id).await?).then_some(()))).await;
    jobs.stop().await;
    if let Ok(error) = failed.try_recv() {
        return Err(error);
    }
    swept.context("The generic runner must reach the marker after applying notification rules")
}

async fn aged_source(db: &TestDatabase, now: DateTime<Utc>) -> Result<(Uuid, Event)> {
    let mut marker = account_event(1)?;
    marker.occurred_at = now - TimeDelta::days(101);
    let mut source = account_event(2)?;
    source.kind = "test.delivery_source".into();
    source.occurred_at = now - TimeDelta::days(100);
    let id = marker.id;
    let events = append_positioned(&db.database, &[marker, source]).await?;
    until(async || Ok(source_exists(db, events[1].id).await?.then_some(()))).await?;
    Ok((id, events[1].clone()))
}

fn retention_producer(
    now: DateTime<Utc>,
    bus: Arc<InProcessLiveBus>,
    history: NotificationHistory,
) -> Result<Arc<NotificationConsumer>> {
    let mut types = core_types();
    types.push(declaration(
        "test.delivery_source",
        NotificationClass::Transactional,
        EmailRule::Always {
            footer: verbatim(
                "Lorebay always sends emails about your file. You can't turn them off.",
            ),
            listed: Some(verbatim("your file")),
            pace: EmailPace::AtOnce,
        },
    ));
    let mut settings = email_pipeline(
        Directory::default(),
        bus,
        Arc::new(TestClock::new(now)),
        vec![EmailClass::Transactional],
    );
    settings.history = history;
    Ok(Arc::new(NotificationConsumer::new(
        Arc::new(TypeRegistry::new(types)?),
        settings,
    )))
}

async fn source_exists(db: &TestDatabase, id: Uuid) -> Result<bool> {
    Ok(read_events(db.database.connection(), Position::START, 20)
        .await?
        .into_iter()
        .any(|event| event.id == id))
}

async fn trim_through(db: &TestDatabase, now: DateTime<Utc>, expired: Uuid) -> Result<()> {
    let core = EventRetentionJob::new(Arc::new(TestClock::new(now)));
    let jobs = JobRunner::start(db.runner_settings(), vec![Arc::new(core)]).await?;
    let trimmed = until(async || Ok((!source_exists(db, expired).await?).then_some(()))).await;
    jobs.stop().await;
    trimmed.context("The Core retention sweep must remove an expired event behind its floor")
}

async fn advance_floor(
    db: &TestDatabase,
    producer: Arc<NotificationConsumer>,
    bus: &InProcessLiveBus,
) -> Result<()> {
    let mut stream = bus.subscribe().await?;
    let jobs = run(db, producer).await?;
    let advanced = async {
        for account in [3, 4] {
            append(&db.database, &[account_event(account)?]).await?;
            assert_eq!(
                hints_for(&mut stream, "inbox", 1).await?,
                BTreeSet::from([Uuid::from_u128(account)])
            );
        }
        Ok::<(), anyhow::Error>(())
    }
    .await;
    jobs.stop().await;
    advanced
}

struct SweepBus {
    bus: Arc<InProcessLiveBus>,
    finished: Notify,
}

impl LiveBus for SweepBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        self.bus.capabilities()
    }

    fn publish<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        self.bus.publish(transaction, hints)
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            assert_eq!(
                age,
                Duration::ZERO,
                "retention hands off committed hints immediately"
            );
            self.bus.drain(database, age).await?;
            self.finished.notify_one();
            Ok(())
        })
    }

    fn announce(&self, presence: Presence) -> BoxFuture<'_, Result<()>> {
        self.bus.announce(presence)
    }

    fn wake(&self) -> BoxFuture<'_, Result<()>> {
        self.bus.wake()
    }

    fn subscribe(&self) -> BoxFuture<'_, Result<BoxStream<'static, LiveMessage>>> {
        self.bus.subscribe()
    }
}

struct ObservedSweep<J> {
    job: J,
    errors: mpsc::UnboundedSender<anyhow::Error>,
}

impl<J: Job> Job for ObservedSweep<J> {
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
            if let Err(error) = self.job.run(context).await {
                let _ = self.errors.send(error);
            }
            Ok(())
        })
    }
}

pub(super) async fn sweep(
    db: &TestDatabase,
    bus: Arc<InProcessLiveBus>,
    now: DateTime<Utc>,
) -> Result<()> {
    let bus = Arc::new(SweepBus {
        bus,
        finished: Notify::new(),
    });
    let job = NotificationRetentionJob::new(bus.clone(), Arc::new(TestClock::new(now)));
    let (errors, mut failed) = mpsc::unbounded_channel();
    let jobs = JobRunner::start(
        db.runner_settings(),
        vec![Arc::new(ObservedSweep { job, errors })],
    )
    .await?;
    let finished = timeout(WAIT, async {
        tokio::select! {
            () = bus.finished.notified() => Ok(()),
            error = failed.recv() => Err(error.context("the sweep stopped reporting")?),
        }
    })
    .await;
    jobs.stop().await;
    finished.context("retention must drain its hints")?
}

async fn replay(database: &Database, producer: &NotificationConsumer, event: &Event) -> Result<()> {
    let read = producer.read(database, from_ref(event)).await?;
    assert_eq!(
        commit_part(database, producer, event, &read, None).await?,
        Applied::Done
    );
    Ok(())
}

fn inbox_query(account: Uuid, limit: u64) -> InboxQuery {
    InboxQuery::builder()
        .account_id(account)
        .tenant_id(Uuid::from_u128(42))
        .limit(limit)
        .build()
}

async fn reserved_codes(db: &TestDatabase, account: Uuid) -> Result<usize> {
    let codes = Query::select()
        .column(Alias::new("code"))
        .from(Alias::new("notification_code"))
        .and_where(Expr::col(Alias::new("account_id")).eq(account))
        .to_owned();
    Ok(db.database.connection().query_all(&codes).await?.len())
}
