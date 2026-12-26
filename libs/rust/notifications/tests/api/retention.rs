use std::collections::BTreeSet;
use std::slice::from_ref;
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use futures_util::stream::{BoxStream, StreamExt};
use lorebay_core::{
    Applied, Event, EventRetentionJob, Hint, LiveBus, LiveBusCapabilities, LiveMessage, LogHandler,
    Position, Presence, read_events,
};
use lorebay_database::{Database, RetentionRule};
use lorebay_jobs::{
    Job, JobContext, JobRunner, ProcessRole, RetentionJob, RunMode, RunnerSettings,
};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    EmailClass, EmailPace, EmailRule, InboxQuery, InboxUpdate, NotificationClass,
    NotificationConsumer, NotificationHistory, NotificationRetentionJob, TypeRegistry, core_types,
    find_update, list_deliveries, list_inbox, mark_read, parse_update_code, retention_rules,
};
use lorebay_types::{Clock, SystemClock};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, DbErr, DeriveIden};
use thiserror::Error;
use tokio::sync::{Notify, mpsc};
use tokio::time::timeout;
use uuid::Uuid;

use super::delivery::{declaration, email_pipeline};
use super::erasure::{counters, insert_updates, space_updates};
use super::helpers::{
    AT, TestClock, TestDatabase, WAIT, append, append_positioned, seed_tenant_people, until,
    with_database,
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
        sweep(db, bus.clone(), now, None).await?;
        assert_eq!(
            list_deliveries(db.database.connection(), account).await?,
            owed,
            "An old intent remains a deduplication key while its source is live"
        );

        advance_floor(db, producer, &bus).await?;
        trim_through(db, now, source.id).await?;
        sweep(db, bus, now, None).await?;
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
async fn retention_keeps_event_intent_for_longer_email_records_when_source_is_gone() -> Result<()> {
    with_database(async |db| {
        let now = AT.parse::<DateTime<Utc>>()?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let account = Uuid::from_u128(2);
        let (_, source) = aged_source(db, now).await?;
        let producer = retention_producer(now, bus.clone(), keeping_email_records(180))?;
        db.register(producer.clone()).await?;
        replay(&db.database, &producer, &source).await?;
        advance_floor(db, producer, &bus).await?;
        trim_through(db, now, source.id).await?;

        sweep(db, bus.clone(), now, None).await?;
        assert_eq!(
            list_deliveries(db.database.connection(), account)
                .await?
                .len(),
            1,
            "The record stays for email_records after its source is gone"
        );
        // The source is 100 days old at `now`.
        sweep(db, bus, now + TimeDelta::days(81), None).await?;
        assert!(
            list_deliveries(db.database.connection(), account)
                .await?
                .is_empty()
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn retention_keeps_event_intent_past_shorter_email_records_when_source_is_live() -> Result<()>
{
    with_database(async |db| {
        let now = AT.parse::<DateTime<Utc>>()?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let account = Uuid::from_u128(2);
        let (marker, source) = aged_source(db, now).await?;
        let producer = retention_producer(now, bus.clone(), keeping_email_records(30))?;
        db.register(producer.clone()).await?;
        replay(&db.database, &producer, &source).await?;
        trim_through(db, now, marker).await?;
        assert!(source_exists(db, source.id).await?);

        sweep(db, bus, now, None).await?;
        assert_eq!(
            list_deliveries(db.database.connection(), account)
                .await?
                .len(),
            1,
            "A live source can be replayed, so its record still stops a second email"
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
    let job = ObservedAgeSweep {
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

fn keeping_email_records(days: u64) -> NotificationHistory {
    NotificationHistory::builder()
        .email_records(Duration::from_secs(days * 86_400))
        .build()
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
            footer: "Lorebay always sends emails about your file. You can't turn them off.".into(),
            listed: Some("your file".into()),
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

#[tokio::test]
async fn retention_holds_late_update_code_from_disappearance() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let producer = consumer(core_types(), Directory::default(), bus.clone(), 0)?;
        db.register(producer.clone()).await?;
        let now = AT.parse::<DateTime<Utc>>()?;
        let mut late = account_event(1)?;
        late.occurred_at = now - TimeDelta::days(200);
        let recent = account_event(2)?;
        let early_account = Uuid::from_u128(1);
        let recent_account = Uuid::from_u128(2);
        let mut stream = bus.subscribe().await?;
        let positioned = append_positioned(database, &[late, recent]).await?;
        let jobs = run(db, producer.clone()).await?;
        let created = hints_for(&mut stream, "inbox", 2).await;
        jobs.stop().await;
        assert_eq!(created?, BTreeSet::from([early_account, recent_account]));
        let prior = update_for(database, early_account, positioned[0].id).await?;
        let new = update_for(database, recent_account, positioned[1].id).await?;
        mark_read(database, &*bus, early_account, &[prior.id]).await?;
        let mut stream = bus.subscribe().await?;

        sweep(db, bus.clone(), now, None).await?;
        assert!(
            find_update(database.connection(), early_account, &prior.code).await?.is_none(),
            "a late consumer files the update by event time, so its update expires on the first sweep"
        );
        assert_eq!(hints_for(&mut stream, "inbox", 1).await?, BTreeSet::from([early_account]));
        assert!(stream.next().now_or_never().is_none(), "a deletion hints only the affected recipients");
        assert_eq!(update_for(database, recent_account, new.event_id).await?.code, new.code);

        sweep(db, bus, now + TimeDelta::days(89), None).await?;
        replay(database, &producer, &positioned[0]).await?;
        let replayed = update_for(database, early_account, prior.event_id).await?;
        assert_eq!(replayed.code, prior.code, "a printed code stays reserved for 90 days after disappearance");
        assert!(!replayed.read, "the last generation's deletion removes its logical read state");
        Ok(())
    }).await
}

#[tokio::test]
async fn retention_creates_no_code_counter_when_account_has_none() -> Result<()> {
    with_database(async |db| {
        let (account, tenant, space) = (Uuid::from_u128(1), Uuid::from_u128(42), Uuid::now_v7());
        seed_tenant_people(db, tenant, &[Uuid::from_u128(10_000)]).await?;
        insert_updates(db, (account, tenant), space, 1).await?;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let mut stream = bus.subscribe().await?;

        let history = NotificationHistory::builder()
            .changes(Duration::from_secs(30 * 86_400))
            .build();
        let at = AT.parse::<DateTime<Utc>>()?;
        let kept = db.runner_settings_keeping(history);
        sweep_with_clock(kept, bus.clone(), at + TimeDelta::days(29), None, None).await?;
        assert_eq!(space_updates(db, account, tenant, space).await?.len(), 1);
        let kept = db.runner_settings_keeping(history);
        sweep_with_clock(kept, bus, at + TimeDelta::days(31), None, None).await?;
        assert!(
            space_updates(db, account, tenant, space).await?.is_empty(),
            "the sweep removes the expired update"
        );
        assert_eq!(
            hints_for(&mut stream, "inbox", 1).await?,
            BTreeSet::from([account])
        );
        assert_eq!(
            counters(db, account).await?,
            0,
            "the sweep locks an account without creating its code counter"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn retention_releases_reservation_when_hold_ends() -> Result<()> {
    with_database(async |db| {
        let bus = Arc::new(InProcessLiveBus::new(100));
        let now = AT.parse::<DateTime<Utc>>()?;
        let (producer, event, prior) = late_update(db, bus.clone(), now).await?;
        sweep(db, bus.clone(), now, None).await?;
        assert!(find_update(db.database.connection(), Uuid::from_u128(1), &prior.code).await?.is_none());
        sweep(db, bus.clone(), now, None).await?;
        let later = now + TimeDelta::days(91);
        sweep(db, bus, later, None).await?;
        grow_code_length(db, producer.clone(), later).await?;

        replay(&db.database, &producer, &event).await?;
        let replayed = update_for(&db.database, Uuid::from_u128(1), event.id).await?;
        assert_eq!(replayed.id, prior.id);
        assert_eq!(prior.code.len(), "up_".len() + 4);
        assert_eq!(
            replayed.code.len(), "up_".len() + 5,
            "an expired reservation cannot pin a replay to its old code after the account grows its code length"
        );
        Ok(())
    }).await
}

#[tokio::test]
async fn retention_holds_code_when_deletion_commits_after_publication_starts() -> Result<()> {
    with_database(async |db| {
        let bus = Arc::new(InProcessLiveBus::new(100));
        let now = AT.parse::<DateTime<Utc>>()?;
        let account = Uuid::from_u128(1);
        let (producer, event, prior) = late_update(db, bus.clone(), now).await?;
        let during_publish = now + TimeDelta::days(2);
        sweep_with_clock(
            db.runner_settings(), bus.clone(), now, Some(during_publish), Some(BusFailure::Drain),
        ).await?;
        assert!(
            find_update(db.database.connection(), account, &prior.code).await?.is_none(),
            "the first runner stops after the deletion commits and before it can observe the absence"
        );

        let restarted_at = now + TimeDelta::days(91);
        sweep(db, bus, restarted_at, None).await?;
        project_account_updates(db, producer.clone(), restarted_at, 1_025).await?;
        let latest = list_inbox(db.database.connection(), &inbox_query(account, 1)).await?;
        assert!(
            matches!(latest.as_slice(), [update] if update.code.len() == "up_".len() + 5),
            "the account allocates five-character codes, so a released reservation cannot be redrawn"
        );
        tokio::try_join!(
            replay(&db.database, &producer, &event),
            replay(&db.database, &producer, &event),
        )?;
        assert_eq!(
            update_for(&db.database, account, event.id).await?.code,
            prior.code,
            "the original code stays reserved while fewer than 90 days have passed since committed absence"
        );
        Ok(())
    }).await
}

#[tokio::test]
async fn retention_preserves_read_state_and_code_when_generation_survives() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let now = AT.parse::<DateTime<Utc>>()?;
        let account = Uuid::from_u128(1);
        let (producer, event, prior) = late_update(db, bus.clone(), now).await?;
        mark_read(database, &*bus, account, &[prior.id]).await?;
        seed_generation(database, prior.id, now).await?;

        sweep(db, bus.clone(), now, None).await?;
        assert!(
            find_update(database.connection(), account, &prior.code)
                .await?
                .is_none()
        );
        replay(database, &producer, &event).await?;
        let replayed = update_for(database, account, event.id).await?;
        assert_eq!(
            replayed.code, prior.code,
            "an inactive generation keeps a code beyond its initial hold"
        );
        assert!(
            replayed.read,
            "a surviving generation keeps the logical read state"
        );

        let mut stream = bus.subscribe().await?;
        sweep(db, bus, now + TimeDelta::days(91), None).await?;
        assert_eq!(
            hints_for(&mut stream, "inbox", 1).await?,
            BTreeSet::from([account])
        );
        assert!(
            stream.next().now_or_never().is_none(),
            "two generations disappearing together hint their recipient once"
        );
        replay(database, &producer, &event).await?;
        let replayed = update_for(database, account, event.id).await?;
        assert_eq!(replayed.code, prior.code);
        assert!(
            !replayed.read,
            "removing the remaining generations clears the logical read state"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn retention_rolls_back_deletion_and_hint_when_publication_fails() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let now = AT.parse::<DateTime<Utc>>()?;
        let account = Uuid::from_u128(1);
        let (_, _, prior) = late_update(db, bus.clone(), now).await?;
        mark_read(database, &*bus, account, &[prior.id]).await?;
        let mut stream = bus.subscribe().await?;

        sweep(db, bus.clone(), now, Some(BusFailure::Publish)).await?;
        let remaining = update_for(database, account, prior.event_id).await?;
        assert_eq!(remaining.code, prior.code);
        assert!(
            remaining.read,
            "an unsuccessful publication rolls back read-state cleanup"
        );
        bus.drain(database, Duration::ZERO).await?;
        assert!(
            stream.next().now_or_never().is_none(),
            "an unsuccessful batch leaves no pending hint"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn retention_drains_committed_hint_when_sweep_is_empty() -> Result<()> {
    with_database(async |db| {
        let database = &db.database;
        let bus = Arc::new(InProcessLiveBus::new(100));
        let now = AT.parse::<DateTime<Utc>>()?;
        let account = Uuid::from_u128(1);
        let (_, _, prior) = late_update(db, bus.clone(), now).await?;
        let mut stream = bus.subscribe().await?;

        sweep(db, bus.clone(), now, Some(BusFailure::Drain)).await?;
        assert!(
            find_update(database.connection(), account, &prior.code)
                .await?
                .is_none(),
            "a failed handoff happens after the deletion commits"
        );
        assert!(stream.next().now_or_never().is_none());
        sweep(db, bus, now, None).await?;
        assert_eq!(
            hints_for(&mut stream, "inbox", 1).await?,
            BTreeSet::from([account])
        );
        Ok(())
    })
    .await
}

#[derive(Clone, Copy, DeriveIden)]
enum Notification {
    AccountId,
    AgentId,
    Code,
    CreatedAt,
    EventId,
    Fields,
    Generation,
    Id,
    Kind,
    ObjectRefs,
    OccurredAt,
    PersonId,
    SpaceId,
    Table,
    TenantId,
    TypeKey,
}

#[derive(Clone, Copy, Debug, Eq, Error, PartialEq)]
pub(super) enum BusFailure {
    #[error("drain failed after the write committed")]
    Drain,
    #[error("publication failed after queuing the hint")]
    Publish,
}

struct SweepBus {
    bus: Arc<InProcessLiveBus>,
    clock: Arc<SweepClock>,
    during_publish: Option<SystemTime>,
    failure: Option<BusFailure>,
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
        Box::pin(async move {
            self.bus.publish(transaction, hints).await?;
            if self.failure == Some(BusFailure::Publish) {
                return Err(BusFailure::Publish.into());
            }
            if let Some(now) = self.during_publish {
                *self.clock.0.write().unwrap_or_else(PoisonError::into_inner) = now;
            }
            Ok(())
        })
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            assert_eq!(
                age,
                Duration::ZERO,
                "retention hands off committed hints immediately"
            );
            if self.failure == Some(BusFailure::Drain) {
                return Err(BusFailure::Drain.into());
            }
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

struct SweepClock(RwLock<SystemTime>);

impl Clock for SweepClock {
    fn now(&self) -> SystemTime {
        *self.0.read().unwrap_or_else(PoisonError::into_inner)
    }
}

struct ObservedAgeSweep {
    job: RetentionJob,
    errors: mpsc::UnboundedSender<anyhow::Error>,
}

impl Job for ObservedAgeSweep {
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

struct ObservedRetention {
    job: NotificationRetentionJob,
    errors: mpsc::UnboundedSender<Option<BusFailure>>,
}

impl Job for ObservedRetention {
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
            let outcome = self.job.run(context).await;
            if let Err(error) = &outcome {
                let cause = error
                    .chain()
                    .find_map(|cause| cause.downcast_ref::<BusFailure>().copied());
                let _ = self.errors.send(cause);
            }
            outcome
        })
    }
}

pub(super) async fn sweep(
    db: &TestDatabase,
    bus: Arc<InProcessLiveBus>,
    now: DateTime<Utc>,
    failure: Option<BusFailure>,
) -> Result<()> {
    sweep_with_clock(db.runner_settings(), bus, now, None, failure).await
}

async fn sweep_with_clock(
    settings: RunnerSettings,
    bus: Arc<InProcessLiveBus>,
    now: DateTime<Utc>,
    during_publish: Option<DateTime<Utc>>,
    failure: Option<BusFailure>,
) -> Result<()> {
    let clock = Arc::new(SweepClock(RwLock::new(now.into())));
    let bus = Arc::new(SweepBus {
        bus,
        clock: clock.clone(),
        during_publish: during_publish.map(Into::into),
        failure,
        finished: Notify::new(),
    });
    let job = NotificationRetentionJob::new(bus.clone(), clock);
    let (errors, mut failed) = mpsc::unbounded_channel();
    let jobs =
        JobRunner::start(settings, vec![Arc::new(ObservedRetention { job, errors })]).await?;
    let finished = timeout(WAIT, async {
        tokio::select! {
            () = bus.finished.notified() => Ok(None),
            cause = failed.recv() => cause.flatten().map(Some).context("the failing job must preserve the bus error in its cause chain"),
        }
    }).await;
    jobs.stop().await;
    assert_eq!(
        finished.context("retention must complete its first publication or drain")??,
        failure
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

async fn update_for(database: &Database, account: Uuid, event: Uuid) -> Result<InboxUpdate> {
    list_inbox(database.connection(), &inbox_query(account, 2_000))
        .await?
        .into_iter()
        .find(|update| update.event_id == event)
        .context("the recipient's update should be in the Inbox")
}

async fn late_update(
    db: &TestDatabase,
    bus: Arc<InProcessLiveBus>,
    now: DateTime<Utc>,
) -> Result<(Arc<NotificationConsumer>, Event, InboxUpdate)> {
    let producer = consumer(core_types(), Directory::default(), bus.clone(), 0)?;
    db.register(producer.clone()).await?;
    let mut event = account_event(1)?;
    event.occurred_at = now - TimeDelta::days(200);
    let positioned = append_positioned(&db.database, &[event]).await?;
    let event = positioned
        .into_iter()
        .next()
        .context("missing positioned event")?;
    let mut stream = bus.subscribe().await?;
    let jobs = run(db, producer.clone()).await?;
    let created = hints_for(&mut stream, "inbox", 1).await;
    jobs.stop().await;
    assert_eq!(created?, BTreeSet::from([Uuid::from_u128(1)]));
    let update = update_for(&db.database, Uuid::from_u128(1), event.id).await?;
    Ok((producer, event, update))
}

async fn replay(database: &Database, producer: &NotificationConsumer, event: &Event) -> Result<()> {
    let read = producer.read(database, from_ref(event)).await?;
    assert_eq!(
        commit_part(database, producer, event, &read, None).await?,
        Applied::Done
    );
    Ok(())
}

const FOUR_CHARACTER_RESERVATIONS: i64 = 1_024;
const EVENT_BATCH: i64 = 50;

async fn grow_code_length(
    db: &TestDatabase,
    producer: Arc<NotificationConsumer>,
    at: DateTime<Utc>,
) -> Result<()> {
    let before_boundary = FOUR_CHARACTER_RESERVATIONS - 1;
    project_account_updates(db, producer.clone(), at, before_boundary).await?;
    let database = &db.database;
    let account = Uuid::from_u128(1);
    let mut boundary = [account_event(1)?, account_event(1)?, account_event(1)?];
    for (offset, event) in (before_boundary..).zip(&mut boundary) {
        event.occurred_at = at + TimeDelta::seconds(offset);
    }
    let events = append_positioned(database, &boundary).await?;
    tokio::try_join!(
        replay(database, &producer, &events[0]),
        replay(database, &producer, &events[0])
    )?;
    let held = update_for(database, account, events[0].id).await?;
    let rows = list_inbox(database.connection(), &inbox_query(account, 2_000)).await?;
    assert_eq!(
        rows.len(),
        1_024,
        "concurrent replays keep one logical update"
    );
    assert!(
        rows.iter().all(|row| row.code.len() == "up_".len() + 4)
            && rows
                .iter()
                .map(|row| &row.code)
                .collect::<BTreeSet<_>>()
                .len()
                == 1_024,
        "the account holds all 1,024 distinct four-character codes before its next allocation"
    );
    tokio::try_join!(
        replay(database, &producer, &events[1]),
        replay(database, &producer, &events[2])
    )?;
    replay(database, &producer, &events[0]).await?;
    let rows = list_inbox(database.connection(), &inbox_query(account, 2_000)).await?;
    assert_eq!(rows.len(), 1_026);
    assert_eq!(
        rows.iter()
            .map(|row| &row.code)
            .collect::<BTreeSet<_>>()
            .len(),
        rows.len()
    );
    assert_eq!(
        find_update(database.connection(), account, &held.code)
            .await?
            .map(|row| row.id),
        Some(held.id),
        "a replay keeps its original code even after the account grows its code length"
    );
    assert_grown_codes(&rows, &events[1..])
}

async fn project_account_updates(
    db: &TestDatabase,
    producer: Arc<NotificationConsumer>,
    at: DateTime<Utc>,
    count: i64,
) -> Result<()> {
    let mut last_id = None;
    for batch_start in (0..count).step_by(EVENT_BATCH as usize) {
        let events = (batch_start..Ord::min(batch_start + EVENT_BATCH, count))
            .map(|index| {
                let mut event = account_event(1)?;
                event.occurred_at = at + TimeDelta::seconds(index);
                Ok(event)
            })
            .collect::<Result<Vec<_>>>()?;
        last_id = events.last().map(|event| event.id);
        append(&db.database, &events).await?;
    }
    let jobs = run(db, producer).await?;
    let reached = until(async || {
        let updates = list_inbox(
            db.database.connection(),
            &inbox_query(Uuid::from_u128(1), 1),
        )
        .await?;
        Ok(updates
            .into_iter()
            .next()
            .filter(|update| Some(update.event_id) == last_id))
    })
    .await;
    jobs.stop().await;
    reached?;
    Ok(())
}

fn assert_grown_codes(rows: &[InboxUpdate], events: &[Event]) -> Result<()> {
    for event in events {
        let grown = rows
            .iter()
            .find(|row| row.event_id == event.id)
            .context("missing update")?;
        assert_eq!(
            grown.code.len(),
            "up_".len() + 5,
            "the 1,025th and later reservations grow prospectively"
        );
        assert_eq!(
            parse_update_code(&grown.code).as_deref(),
            Some(grown.code.as_str())
        );
    }
    Ok(())
}

async fn seed_generation(database: &Database, id: Uuid, occurred_at: DateTime<Utc>) -> Result<()> {
    let fields = [
        Notification::Id,
        Notification::Code,
        Notification::AccountId,
        Notification::TenantId,
        Notification::PersonId,
        Notification::EventId,
        Notification::TypeKey,
        Notification::Kind,
        Notification::ObjectRefs,
        Notification::SpaceId,
        Notification::AgentId,
        Notification::Fields,
        Notification::CreatedAt,
    ];
    database
        .write(async |transaction| {
            let selection = Query::select()
                .columns(fields)
                .expr(2)
                .expr(occurred_at.fixed_offset())
                .from(Notification::Table)
                .and_where(Expr::col(Notification::Id).eq(id))
                .and_where(Expr::col(Notification::Generation).eq(1))
                .take();
            let mut insert = Query::insert();
            insert
                .into_table(Notification::Table)
                .columns(
                    fields
                        .into_iter()
                        .chain([Notification::Generation, Notification::OccurredAt]),
                )
                .select_from(selection)
                .map_err(|error| DbErr::Custom(error.to_string()))?;
            transaction.execute(&insert).await?;
            Ok::<_, DbErr>(())
        })
        .await?;
    Ok(())
}
