use std::collections::BTreeSet;
use std::sync::{Arc, PoisonError};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    ChangeConsumer, Event, EventWake, LiveBus, LogConsumerJob, Position, applied_position,
};
use lorebay_jobs::{Job, JobContext, JobRunner, ProcessRole, RunMode, RunningJobs};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Channel, CurrentNotification, DeliveryState, EmailClass, InboxUpdate, Instance, InstanceRole,
    NotificationConsumer, NotificationFacts, NotificationRetentionJob, NotifierCapabilities,
    PipelineSettings, RebuildError, RecipientDirectory, SwitchError, TypeRegistry, core_types,
    find_update, list_deliveries, list_inbox, mark_read, notification_instances, start_rebuild,
    switch_generation, update_id,
};
use lorebay_types::{Clock, SystemClock};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DeriveIden};
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, WAIT, append_positioned, released, run_worker,
    until, with_database, worker_settings,
};
use super::inbox::inbox_query;
use super::pipeline::{Directory, account_event, run};

const ACCOUNT: u128 = 1;
const ADDRESS: &str = "sam@example.test";
const TYPE_KEY: &str = "account.password_changed";

#[tokio::test]
async fn rebuild_rewrites_inbox_without_email() -> Result<()> {
    with_database(async |db| {
        let fixture = Fixture::new(4)?;
        let active = fixture.active();
        db.register(active.clone()).await?;
        let applied = append_positioned(&db.database, &fixture.events[..3]).await?;
        let notifier = Arc::new(CapturingNotifier::default());
        let settings = worker_settings(
            fixture.directory.clone(),
            fixture.clock.clone(),
            notifier.clone(),
            None,
        )?;
        let worker = run_worker(db, TypeRegistry::new(core_types())?, settings).await?;
        let (retired, mut ends) = run_observed(db, active).await?;
        let before = read_before_rebuild(db, &fixture, &notifier, &applied).await?;

        let building = fixture.rebuild(db).await?;
        let rebuilding = run(db, building.clone()).await?;
        reach(db, building.name(), applied[2].position).await?;
        assert_eq!(
            fixture.switch(db).await?,
            Instance::builder()
                .generation(2)
                .role(InstanceRole::Active)
                .build(),
            "the switch makes the rebuilt generation active"
        );
        assert_switched(db, &before, &notifier).await?;
        assert_eq!(
            timeout(WAIT, ends.recv()).await?,
            Some(RunEnd::Returned),
            "the idle retired instance returns from its run, freeing its lease"
        );
        let fourth = append_positioned(&db.database, &fixture.events[3..]).await?;
        assert_fenced(db, ends, &fourth[0], building.name(), &notifier).await?;
        rebuilding.stop().await;
        retired.stop().await;
        worker.stop().await;
        assert_cleaned_up(db, &fixture, &before).await
    })
    .await
}

#[tokio::test]
async fn list_inbox_continues_across_switch() -> Result<()> {
    with_database(async |db| {
        let fixture = Fixture::new(12)?;
        let connection = db.database.connection();
        let active = fixture.active();
        db.register(active.clone()).await?;
        let applied = append_positioned(&db.database, &fixture.events).await?;
        let last = applied[11].position;
        apply_through(db, &active, last).await?;
        let mut query = inbox_query(account(), Uuid::now_v7(), 10);
        let first = list_inbox(connection, &query).await?;

        let building = fixture.rebuild(db).await?;
        apply_through(db, &building, last).await?;
        fixture.switch(db).await?;
        query.before = first.last().map(|update| update.id);
        let second = list_inbox(connection, &query).await?;
        assert_eq!(
            (first.len(), second.len()),
            (10, 2),
            "the cursor read before the switch continues in the rebuilt generation"
        );
        let listed: Vec<_> = first
            .iter()
            .chain(&second)
            .map(|update| update.id)
            .collect();
        let expected: BTreeSet<_> = fixture
            .events
            .iter()
            .map(|event| update_id(event, account(), TYPE_KEY))
            .collect();
        assert_eq!(
            (listed.len(), listed.into_iter().collect::<BTreeSet<_>>()),
            (expected.len(), expected),
            "the pages repeat no update and miss none"
        );
        Ok(())
    })
    .await
}

struct Fixture {
    events: Vec<Event>,
    directory: Directory,
    registry: Arc<TypeRegistry>,
    bus: Arc<InProcessLiveBus>,
    clock: Arc<TestClock>,
}

impl Fixture {
    fn new(count: usize) -> Result<Self> {
        let events = (0..count)
            .map(|_| account_event(ACCOUNT))
            .collect::<Result<Vec<_>>>()?;
        let mut directory = Directory::default();
        directory.addresses.insert(account(), ADDRESS.into());
        directory
            .zones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(account(), "Europe/Berlin".into());
        for event in &events {
            directory.current.insert(
                (account(), event.id),
                CurrentNotification::Ready(NotificationFacts::default()),
            );
        }
        Ok(Self {
            events,
            directory,
            registry: Arc::new(TypeRegistry::new(core_types())?),
            bus: Arc::new(InProcessLiveBus::new(100)),
            clock: Arc::new(TestClock::new(AT.parse::<DateTime<Utc>>()?)),
        })
    }

    fn settings(&self) -> PipelineSettings {
        PipelineSettings::builder()
            .directory(Arc::new(self.directory.clone()) as Arc<dyn RecipientDirectory>)
            .bus(self.bus.clone() as Arc<dyn LiveBus>)
            .released(released(&[]))
            .notifier(NotifierCapabilities {
                channels: vec![Channel::Email],
                classes: vec![EmailClass::Security],
            })
            .clock(self.clock())
            .build()
    }

    fn clock(&self) -> Arc<dyn Clock> {
        self.clock.clone()
    }

    fn active(&self) -> Arc<NotificationConsumer> {
        Arc::new(NotificationConsumer::new(
            self.registry.clone(),
            self.settings(),
        ))
    }

    async fn rebuild(&self, db: &TestDatabase) -> Result<Arc<NotificationConsumer>, RebuildError> {
        start_rebuild(
            &db.database,
            self.registry.clone(),
            self.settings(),
            self.clock(),
        )
        .await
    }

    async fn switch(&self, db: &TestDatabase) -> Result<Instance, SwitchError> {
        switch_generation(&db.database, &*self.bus, self.clock()).await
    }
}

/// How one run of the generation-1 instance ended.
#[derive(Debug, Eq, PartialEq)]
enum RunEnd {
    Failed,
    Returned,
}

struct ObservedRuns {
    job: LogConsumerJob,
    ends: UnboundedSender<RunEnd>,
}

impl Job for ObservedRuns {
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
            let end = if outcome.is_ok() {
                RunEnd::Returned
            } else {
                RunEnd::Failed
            };
            let _ = self.ends.send(end);
            outcome
        })
    }
}

#[derive(DeriveIden)]
enum Notification {
    EventId,
    Generation,
    Table,
}

fn account() -> Uuid {
    Uuid::from_u128(ACCOUNT)
}

async fn read_before_rebuild(
    db: &TestDatabase,
    fixture: &Fixture,
    notifier: &CapturingNotifier,
    applied: &[Event],
) -> Result<Vec<InboxUpdate>> {
    until(async || {
        let sent = list_deliveries(db.database.connection(), account())
            .await?
            .iter()
            .filter(|intent| intent.state == DeliveryState::Sent)
            .count();
        Ok((sent == 3 && notifier.emails().len() == 3).then_some(()))
    })
    .await?;
    let first = update_id(&applied[0], account(), TYPE_KEY);
    mark_read(&db.database, &*fixture.bus, account(), &[first]).await?;
    let before = inbox(db).await?;
    assert_eq!(
        before
            .iter()
            .map(|update| (update.id, update.read))
            .collect::<BTreeSet<_>>(),
        applied
            .iter()
            .map(|event| {
                let id = update_id(event, account(), TYPE_KEY);
                (id, id == first)
            })
            .collect(),
        "the active instance writes one update per event"
    );
    Ok(before)
}

async fn assert_switched(
    db: &TestDatabase,
    before: &[InboxUpdate],
    notifier: &CapturingNotifier,
) -> Result<()> {
    let connection = db.database.connection();
    let after = inbox(db).await?;
    assert_eq!(
        states(&after),
        states(before),
        "the rebuilt Inbox keeps each update's ID, code and read state"
    );
    for update in before {
        let found = find_update(connection, account(), &update.code)
            .await?
            .context("a printed code finds its update after the switch")?;
        assert_eq!(found.id, update.id);
    }
    let intents = list_deliveries(connection, account()).await?;
    assert!(
        intents.len() == 3 && notifier.emails().len() == 3,
        "the rebuild owes no email for events the active instance applied"
    );
    assert_eq!(
        notification_instances(connection).await?,
        [Instance::builder()
            .generation(2)
            .role(InstanceRole::Active)
            .build()],
        "a retired generation is not listed"
    );
    Ok(())
}

async fn assert_fenced(
    db: &TestDatabase,
    mut ends: UnboundedReceiver<RunEnd>,
    fourth: &Event,
    switched: &str,
    notifier: &CapturingNotifier,
) -> Result<()> {
    assert_eq!(
        timeout(WAIT, ends.recv()).await?,
        Some(RunEnd::Returned),
        "a later run of the retired instance steps aside"
    );
    reach(db, switched, fourth.position).await?;
    until(async || Ok((notifier.emails().len() == 4).then_some(()))).await?;
    let source = format!("event:{}", fourth.id);
    let intents = list_deliveries(db.database.connection(), account()).await?;
    assert_eq!(
        intents
            .iter()
            .filter(|intent| intent.source_key == source)
            .count(),
        1,
        "the switched instance owes one email for a later event"
    );
    assert!(
        position(db, &retired_consumer()).await? < Some(fourth.position)
            && !stored_events(db, 1).await?.contains(&fourth.id),
        "the retired instance writes nothing for a later event"
    );
    assert!(
        inbox(db)
            .await?
            .iter()
            .any(|update| update.event_id == fourth.id),
        "the switched instance writes the later event's update"
    );
    Ok(())
}

async fn assert_cleaned_up(
    db: &TestDatabase,
    fixture: &Fixture,
    before: &[InboxUpdate],
) -> Result<()> {
    sweep_retired(db, fixture).await?;
    assert!(
        stored_events(db, 1).await?.is_empty(),
        "retention removes the retired generation's updates"
    );
    let after = states(&inbox(db).await?);
    assert!(
        after.len() == 4 && states(before).is_subset(&after),
        "removing the retired generation keeps the active updates' codes and read state"
    );
    Ok(())
}

/// Runs notifications retention until it removes the retired generation-1 instance's position.
async fn sweep_retired(db: &TestDatabase, fixture: &Fixture) -> Result<()> {
    let job = NotificationRetentionJob::new(fixture.bus.clone(), fixture.clock());
    let jobs = JobRunner::start(db.runner_settings(), vec![Arc::new(job)]).await?;
    let removed = until(async || {
        Ok(position(db, &retired_consumer())
            .await?
            .is_none()
            .then_some(()))
    })
    .await;
    jobs.stop().await;
    removed.context("retention removes the retired instance's position")
}

async fn run_observed(
    db: &TestDatabase,
    consumer: Arc<NotificationConsumer>,
) -> Result<(RunningJobs, UnboundedReceiver<RunEnd>)> {
    let (ends, received) = mpsc::unbounded_channel();
    let job = LogConsumerJob::new(consumer, EventWake::default(), Arc::new(SystemClock))?;
    let observed = ObservedRuns { job, ends };
    let jobs = JobRunner::start(db.runner_settings(), vec![Arc::new(observed)]).await?;
    Ok((jobs, received))
}

async fn apply_through(
    db: &TestDatabase,
    consumer: &Arc<NotificationConsumer>,
    target: Position,
) -> Result<()> {
    let jobs = run(db, consumer.clone()).await?;
    let reached = reach(db, consumer.name(), target).await;
    jobs.stop().await;
    reached
}

async fn reach(db: &TestDatabase, consumer: &str, target: Position) -> Result<()> {
    until(async || Ok((position(db, consumer).await? >= Some(target)).then_some(()))).await
}

async fn position(db: &TestDatabase, consumer: &str) -> Result<Option<Position>> {
    Ok(applied_position(db.database.connection(), consumer).await?)
}

fn retired_consumer() -> String {
    instance(1, InstanceRole::Active).consumer()
}

fn instance(generation: i32, role: InstanceRole) -> Instance {
    Instance::builder()
        .generation(generation)
        .role(role)
        .build()
}

async fn inbox(db: &TestDatabase) -> Result<Vec<InboxUpdate>> {
    let query = inbox_query(account(), Uuid::now_v7(), 10);
    Ok(list_inbox(db.database.connection(), &query).await?)
}

fn states(updates: &[InboxUpdate]) -> BTreeSet<(Uuid, String, bool)> {
    updates
        .iter()
        .map(|update| (update.id, update.code.clone(), update.read))
        .collect()
}

/// The event IDs of the stored updates of one generation; no public read shows an inactive generation.
async fn stored_events(db: &TestDatabase, generation: i32) -> Result<Vec<Uuid>> {
    let select = Query::select()
        .column(Notification::EventId)
        .from(Notification::Table)
        .and_where(Expr::col(Notification::Generation).eq(generation))
        .to_owned();
    db.database
        .connection()
        .query_all(&select)
        .await?
        .iter()
        .map(|row| Ok(row.try_get_by_index(0)?))
        .collect()
}
