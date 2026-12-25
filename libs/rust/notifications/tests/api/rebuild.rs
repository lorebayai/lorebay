use std::collections::BTreeSet;
use std::slice::from_ref;
use std::sync::{Arc, PoisonError};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use futures_util::{FutureExt, StreamExt};
use lorebay_core::{
    ChangeConsumer, Event, EventWake, HandlerFailure, Hint, LiveBus, LogConsumerJob, Position,
    RESYNC_KIND, Scope, applied_position, head_position, parked_events, unapplied_parks,
};
use lorebay_jobs::{Job, JobContext, JobRunner, ProcessRole, RunMode, RunningJobs};
use lorebay_live::InProcessLiveBus;
use lorebay_notifications::{
    Channel, CurrentNotification, DEFAULT_DIGEST_TIMER, DeliveryIntent, DeliveryState, EmailClass,
    InboxUpdate, Instance, InstanceRole, NotificationConsumer, NotificationFacts,
    NotificationRetentionJob, NotifierCapabilities, PipelineSettings, RebuildError,
    RecipientDirectory, SwitchError, TypeRegistry, core_types, find_update, list_deliveries,
    list_inbox, mark_read, notification_instances, start_rebuild, switch_generation, update_id,
};
use lorebay_types::{Clock, SystemClock};
use sea_orm::sea_query::{Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DeriveIden};
use serde_json::json;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::time::timeout;
use uuid::Uuid;

use super::digest::{add_member, assert_due, run_digest, scheduling_events, seed_schedule};
use super::helpers::{
    AT, CapturingNotifier, TestClock, TestDatabase, WAIT, append_positioned, released, run_worker,
    seed_directory, take_hints, until, with_database, worker_settings,
};
use super::inbox::inbox_query;
use super::pipeline::{Directory, account_event, consumer, fan_out, run};
use super::recovery::InterruptedDrain;

const ACCOUNT: u128 = 1;
const ADDRESS: &str = "sam@example.test";
const TYPE_KEY: &str = "account.password_changed";
const EMAIL_CHANGE: &str = "account.email_changed";
const PREVIOUS_ADDRESS: &str = "sam.harbor@example.test";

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
async fn rebuild_writes_intent_when_event_is_past_active_position() -> Result<()> {
    with_database(async |db| {
        let fixture = Fixture::new(3)?;
        let connection = db.database.connection();
        let active = fixture.active();
        db.register(active.clone()).await?;
        let applied = append_positioned(&db.database, &fixture.events[..2]).await?;
        apply_through(db, &active, applied[1].position).await?;
        let before = list_deliveries(connection, account()).await?;
        assert_eq!(
            before.len(),
            2,
            "the active instance owes an email per event"
        );
        let third = append_positioned(&db.database, &fixture.events[2..]).await?;
        fixture.bus.drain(&db.database, Duration::ZERO).await?;
        let mut hints = fixture.bus.subscribe().await?;

        let building = fixture.rebuild(db).await?;
        apply_through(db, &building, third[0].position).await?;
        fixture.bus.drain(&db.database, Duration::ZERO).await?;
        let rebuilt = list_deliveries(connection, account()).await?;
        assert_eq!(
            (rebuilt.len(), sources(&rebuilt)),
            (3, sources_of(&fixture.events)),
            "the rebuild owes an email for the event past the active position"
        );
        assert!(
            ids(&before).is_subset(&ids(&rebuilt)),
            "events the active instance applied keep its intents"
        );
        assert!(
            hints.next().now_or_never().is_none(),
            "a building instance publishes no Inbox hint"
        );

        apply_through(db, &active, third[0].position).await?;
        assert_eq!(
            ids(&list_deliveries(connection, account()).await?),
            ids(&rebuilt),
            "the active instance writes no second intent for the event the rebuild covered"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn switch_generation_resyncs_streams_when_rebuild_wrote_update_past_active_position()
-> Result<()> {
    with_database(async |db| {
        let fixture = Fixture::new(3)?;
        let active = fixture.active();
        db.register(active.clone()).await?;
        let applied = append_positioned(&db.database, &fixture.events[..2]).await?;
        apply_through(db, &active, applied[1].position).await?;
        let third = append_positioned(&db.database, &fixture.events[2..]).await?;
        fixture.bus.drain(&db.database, Duration::ZERO).await?;
        let mut hints = fixture.bus.subscribe().await?;

        let building = fixture.rebuild(db).await?;
        apply_through(db, &building, third[0].position).await?;
        fixture.switch(db).await?;
        let message = timeout(WAIT, hints.next())
            .await?
            .context("the bus stays open")?;
        assert_eq!(
            take_hints(message)?,
            [Hint {
                scope: Scope::All,
                kinds: BTreeSet::from([RESYNC_KIND.to_owned()]),
            }],
            "the rebuild hints nothing for its update past the active position, so the switch resyncs every stream"
        );
        let update = update_id(&third[0], account(), TYPE_KEY);
        assert!(
            inbox(db).await?.iter().any(|listed| listed.id == update),
            "the Inbox shows the update the switch made visible"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rebuild_writes_no_intent_when_active_instance_has_no_position() -> Result<()> {
    with_database(async |db| {
        let fixture = Fixture::new(3)?;
        let applied = append_positioned(&db.database, &fixture.events).await?;
        until(async || {
            Ok(
                (head_position(db.database.connection()).await? >= applied[2].position)
                    .then_some(()),
            )
        })
        .await?;
        let building = fixture.rebuild(db).await?;
        assert!(
            matches!(
                fixture.switch(db).await,
                Err(SwitchError::Behind { active: None, .. })
            ),
            "with no active position, the switch waits until the rebuild reaches the log head"
        );
        apply_through(db, &building, applied[2].position).await?;
        assert!(
            list_deliveries(db.database.connection(), account())
                .await?
                .is_empty(),
            "an active instance with no position starts at the head and owes no earlier email"
        );
        fixture.switch(db).await?;
        assert_eq!(
            inbox(db).await?.len(),
            3,
            "the rebuild writes each event's update"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn switch_generation_returns_behind_when_rebuild_lags() -> Result<()> {
    with_database(async |db| {
        let fixture = Fixture::new(3)?;
        let last = fixture.serve(db).await?;
        fixture.rebuild(db).await?;
        let refused = fixture.switch(db).await;
        assert!(
            matches!(refused, Err(SwitchError::Behind { building: Some(rebuilt), active: Some(served) })
                if rebuilt < served && served == last),
            "the switch waits until the rebuild reaches the active instance's position"
        );
        assert_eq!(
            notification_instances(db.database.connection()).await?,
            [
                instance(1, InstanceRole::Active),
                instance(2, InstanceRole::Building)
            ],
            "a refused switch keeps generation 1 active"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn switch_generation_returns_behind_when_rebuild_lacks_partly_applied_event() -> Result<()> {
    with_database(async |db| {
        let (event, directory) = fan_out(501)?;
        seed_directory(db, event.tenant_id, &directory).await?;
        let served_start = head_position(db.database.connection()).await?;
        let clock = Arc::new(TestClock::new(AT.parse()?));
        let building = start_rebuild(
            &db.database,
            Arc::new(TypeRegistry::new(core_types())?),
            scheduling_settings(directory.clone(), clock.clone()),
            clock.clone(),
        )
        .await?;
        apply_through(db, &building, served_start).await?;

        let interrupted = Arc::new(InterruptedDrain::default());
        let active = consumer(core_types(), directory, interrupted.clone(), 0)?;
        db.register(active.clone()).await?;
        let partial = append_positioned(&db.database, from_ref(&event)).await?[0].position;
        let serving = run(db, active.clone()).await?;
        interrupted.reached().await?;
        interrupted.stop(serving).await?;
        let served = position(db, active.name()).await?;

        let bus = InProcessLiveBus::default();
        let refused = switch_generation(&db.database, &bus, clock.clone()).await;
        assert!(
            matches!(refused, Err(SwitchError::Behind { building: Some(rebuilt), active: Some(reached) })
                if served <= Some(rebuilt) && rebuilt < reached && reached == partial),
            "the recipients the active instance applied so far keep their updates only in its generation"
        );
        apply_through(db, &building, partial).await?;
        assert_eq!(
            switch_generation(&db.database, &bus, clock).await?,
            instance(2, InstanceRole::Active),
            "once the rebuild applies the partly applied event, the switch goes ahead"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn switch_generation_returns_parked_events_when_instance_has_unapplied_park() -> Result<()> {
    with_database(async |db| {
        let mut fixture = Fixture::new(3)?;
        fixture.events[1].schema_version = 2;
        let last = fixture.serve(db).await?;
        let building = fixture.rebuild(db).await?;
        apply_through(db, &building, last).await?;
        assert!(
            matches!(
                fixture.switch(db).await,
                Err(SwitchError::ParkedEvents { count: 2 })
            ),
            "the switch waits until both instances apply their parked event"
        );

        let later = later_build()?;
        let active = NotificationConsumer::new(later.clone(), fixture.settings());
        apply_parks(db, Arc::new(active)).await?;
        assert!(
            matches!(
                fixture.switch(db).await,
                Err(SwitchError::ParkedEvents { count: 1 })
            ),
            "the switch waits until the rebuild applies its parked event"
        );
        let building = instance(2, InstanceRole::Building);
        let rebuild = NotificationConsumer::for_instance(later, fixture.settings(), building);
        apply_parks(db, Arc::new(rebuild)).await?;
        assert_eq!(
            fixture.switch(db).await?,
            instance(2, InstanceRole::Active),
            "the switch goes through once neither instance has an unapplied park"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn switch_generation_returns_nothing_building_when_no_rebuild_started() -> Result<()> {
    with_database(async |db| {
        assert!(
            matches!(
                Fixture::new(0)?.switch(db).await,
                Err(SwitchError::NothingBuilding)
            ),
            "a switch needs a building generation"
        );
        assert_eq!(
            notification_instances(db.database.connection()).await?,
            [instance(1, InstanceRole::Active)],
            "the seeded generation stays active"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn start_rebuild_returns_pending_when_earlier_generation_remains() -> Result<()> {
    with_database(async |db| {
        let fixture = Fixture::new(3)?;
        let active = fixture.active();
        db.register(active.clone()).await?;
        let applied = append_positioned(&db.database, &fixture.events).await?;
        let last = applied.last().context("the fixture has events")?.position;
        let first = run(db, active.clone()).await?;
        reach(db, active.name(), last).await?;
        let building = fixture.rebuild(db).await?;
        assert!(
            matches!(fixture.rebuild(db).await, Err(RebuildError::Pending)),
            "a second rebuild waits for the first"
        );
        apply_through(db, &building, last).await?;
        fixture.switch(db).await?;
        assert!(
            matches!(fixture.rebuild(db).await, Err(RebuildError::Pending)),
            "a rebuild waits until retention removes the retired generation"
        );

        sweep_retired(db, &fixture).await?;
        let next = fixture.rebuild(db).await?;
        assert_eq!(
            (
                next.name(),
                notification_instances(db.database.connection()).await?
            ),
            (
                "notifications_3",
                vec![
                    instance(2, InstanceRole::Active),
                    instance(3, InstanceRole::Building)
                ]
            ),
            "once retention removes the retired generation, the next rebuild builds generation 3"
        );
        apply_through(db, &next, last).await?;
        assert_eq!(
            fixture.switch(db).await?,
            instance(3, InstanceRole::Active),
            "generation 3 takes its lease slot from the idle retired generation-1 job and switches"
        );
        first.stop().await;
        assert_eq!(
            inbox(db).await?.len(),
            3,
            "reads take the active generation, which the rebuild filled with every update"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rebuild_keeps_email_change_when_previous_address_is_gone() -> Result<()> {
    with_database(async |db| {
        let mut fixture = email_changes()?;
        let changed = fixture.events[0].id;
        fixture
            .directory
            .previous
            .insert(changed, PREVIOUS_ADDRESS.into());
        let active = fixture.active();
        db.register(active.clone()).await?;
        let applied = append_positioned(&db.database, &fixture.events).await?;
        apply_through(db, &active, applied[0].position).await?;
        let connection = db.database.connection();
        let sent = ids(&list_deliveries(connection, account()).await?);
        assert_eq!(
            sent.len(),
            1,
            "the active instance applies the change while its replaced address is kept"
        );
        let ids_before: Vec<_> = inbox(db).await?.iter().map(|update| update.id).collect();
        mark_read(&db.database, &*fixture.bus, account(), &ids_before).await?;
        let before = states(&inbox(db).await?);

        // The replaced address is kept only until the active instance applies its event.
        fixture.directory.previous.clear();
        let building = fixture.rebuild(db).await?;
        apply_through(db, &building, applied[0].position).await?;
        assert_eq!(
            unapplied_parks(connection, building.name()).await?,
            0,
            "a replayed email change sends nothing, so it needs no replaced address"
        );
        assert_eq!(
            fixture.switch(db).await?,
            instance(2, InstanceRole::Active),
            "nothing parked holds the switch back"
        );
        assert_eq!(
            states(&inbox(db).await?),
            before,
            "codes and read state follow the update ID, which the rebuild derives the same way"
        );
        assert_eq!(
            ids(&list_deliveries(connection, account()).await?),
            sent,
            "the active instance already sent the change's email"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rebuild_parks_email_change_after_switch_when_previous_address_is_gone() -> Result<()> {
    with_database(async |db| {
        let fixture = email_changes()?;
        db.register(fixture.active()).await?;
        let building = fixture.rebuild(db).await?;
        fixture.switch(db).await?;
        let applied = append_positioned(&db.database, &fixture.events).await?;
        apply_through(db, &building, applied[0].position).await?;
        let connection = db.database.connection();
        let missing = HandlerFailure::builder()
            .code("missing_previous_address")
            .step("previous_address")
            .build();
        let parked: Vec<_> = parked_events(connection, building.name())
            .await?
            .into_iter()
            .map(|parked| (parked.event_id, parked.error))
            .collect();
        assert_eq!(
            parked,
            [(applied[0].id, missing.to_string())],
            "the switched instance emails the change, and only the replaced address may get it"
        );
        assert!(
            list_deliveries(connection, account()).await?.is_empty(),
            "the current address may belong to whoever took over the account"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn rebuild_moves_next_digest_when_profile_change_is_past_active_position() -> Result<()> {
    with_database(async |db| {
        let clock = Arc::new(TestClock::new("2026-12-04T05:00:00Z".parse()?));
        let (template, mut directory) = fan_out(1)?;
        let (profile, _) = scheduling_events(template)?;
        let (account, marker, tenant) =
            (Uuid::from_u128(1), Uuid::from_u128(3), Uuid::from_u128(999));
        let timer = DEFAULT_DIGEST_TIMER;
        seed_schedule(db, &clock, account, (8, "America/New_York"), timer).await?;
        add_member(&mut directory, account, tenant, account, "Europe/Berlin");
        seed_schedule(db, &clock, marker, (8, "Europe/Berlin"), timer).await?;
        add_member(&mut directory, marker, tenant, marker, "Europe/Berlin");
        seed_directory(db, Some(tenant), &directory).await?;
        let registry = Arc::new(TypeRegistry::new(core_types())?);
        let settings = scheduling_settings(directory.clone(), clock.clone());
        let active = NotificationConsumer::new(registry.clone(), settings.clone());
        db.register(Arc::new(active)).await?;
        let applied = append_positioned(&db.database, &[profile]).await?;

        let building = start_rebuild(&db.database, registry, settings, clock.clone()).await?;
        apply_through(db, &building, applied[0].position).await?;
        switch_generation(&db.database, &InProcessLiveBus::default(), clock.clone()).await?;
        let earlier = "2026-12-04T07:00:00Z".parse()?;
        clock.set(earlier);
        run_digest(db, &directory, &clock, timer, (marker, 1)).await?;
        assert_due(db, account, &[earlier]).await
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
            bus: Arc::new(InProcessLiveBus::default()),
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

    /// Registers the active instance and applies every event; returns the last event's position.
    async fn serve(&self, db: &TestDatabase) -> Result<Position> {
        let active = self.active();
        db.register(active.clone()).await?;
        let applied = append_positioned(&db.database, &self.events).await?;
        let last = applied.last().context("the fixture has events")?.position;
        apply_through(db, &active, last).await?;
        Ok(last)
    }
}

/// How one run of the generation-1 instance ended.
#[derive(Debug, Eq, PartialEq)]
pub(super) enum RunEnd {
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

fn email_changes() -> Result<Fixture> {
    let mut fixture = Fixture::new(1)?;
    for event in &mut fixture.events {
        event.kind = EMAIL_CHANGE.into();
        event.metadata.insert("via".into(), json!("password"));
    }
    Ok(fixture)
}

fn scheduling_settings(directory: Directory, clock: Arc<TestClock>) -> PipelineSettings {
    PipelineSettings::builder()
        .directory(Arc::new(directory) as Arc<dyn RecipientDirectory>)
        .bus(Arc::new(InProcessLiveBus::default()) as Arc<dyn LiveBus>)
        .released(released(&[]))
        .notifier(NotifierCapabilities {
            channels: vec![Channel::Email],
            classes: vec![EmailClass::Transactional],
        })
        .clock(clock as Arc<dyn Clock>)
        .build()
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

pub(super) async fn run_observed(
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

/// The core types, with password changes also read at the schema version the fixture parks.
fn later_build() -> Result<Arc<TypeRegistry>> {
    let mut types = core_types();
    let notice = types
        .iter_mut()
        .find(|notice| notice.key == TYPE_KEY)
        .context("the core types include password changes")?;
    for versions in notice.moments.values_mut() {
        versions.push(2);
    }
    Ok(Arc::new(TypeRegistry::new(types)?))
}

/// Runs the instance until its start replays every parked event it now reads.
async fn apply_parks(db: &TestDatabase, consumer: Arc<NotificationConsumer>) -> Result<()> {
    let name = consumer.name().to_owned();
    let jobs = run(db, consumer).await?;
    let connection = db.database.connection();
    let applied =
        until(async || Ok((unapplied_parks(connection, &name).await? == 0).then_some(()))).await;
    jobs.stop().await;
    applied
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

fn ids(intents: &[DeliveryIntent]) -> BTreeSet<Uuid> {
    intents.iter().map(|intent| intent.id).collect()
}

fn sources(intents: &[DeliveryIntent]) -> BTreeSet<String> {
    intents
        .iter()
        .map(|intent| intent.source_key.clone())
        .collect()
}

fn sources_of(events: &[Event]) -> BTreeSet<String> {
    events
        .iter()
        .map(|event| format!("event:{}", event.id))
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
