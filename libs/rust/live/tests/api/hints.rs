use std::collections::{BTreeMap, BTreeSet};
use std::future::pending;
use std::slice::from_ref;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result, bail};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use futures_util::stream::BoxStream;
use lorebay_core::{
    Actor, ActorChannel, ActorKind, ChangeConsumer, Event, EventLog, EventScopes, EventWake,
    HOLDER_ACCOUNT_ID, HandlerFailure, Hint, LiveBus, LiveBusCapabilities, LiveMessage,
    LogConsumerJob, Presence, RecordRef, Refs, Scope, register_positions,
};
use lorebay_database::{Backend, Database, DatabaseTimeout, is_database_timeout};
use lorebay_jobs::{JobRunner, RunningJobs};
use lorebay_live::{LiveHintConsumer, Settings};
use lorebay_types::{Clock, Parts};
use sea_orm::{ConnAcquireErr, DatabaseTransaction, DbErr};
use uuid::{NoContext, Timestamp, Uuid};

use crate::helpers::{PublishError, TestDatabase, message, test_database};

#[tokio::test]
async fn live_hint_consumer_publishes_kinds_to_related_scopes() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let mut receiver = bus.subscribe().await?;
    let consumer = LiveHintConsumer::new(
        bus.clone(),
        BTreeMap::new(),
        Settings::default().reload_after,
    );
    let handler = consumer
        .after_commit()
        .context("the consumer reads the log")?;
    let kinds = [
        ("task.created", "tasks"),
        ("goal.created", "goals"),
        ("file.created", "files"),
        ("space.created", "spaces"),
        ("member.created", "members"),
        ("agent.created", "agents"),
        ("comment.created", "comments"),
        ("pin.created", "pins"),
        ("figure.created", "figures"),
        ("request.created", "requests"),
        ("knowledge.created", "knowledge"),
        ("tenant.created", "tenant"),
        ("person.created", "members"),
        ("agent_sign_in.created", "agents"),
        ("host.created", "host"),
    ];
    let tenant = Uuid::now_v7();
    let (events, mut expected) = scoped_events(tenant, Utc::now());
    let tenant_events = kinds
        .iter()
        .map(|(kind, _)| event(kind, Some(tenant), Utc::now()));
    expected.insert(
        Scope::Tenant { tenant_id: tenant },
        kinds.map(|(_, kind)| kind.to_owned()).into(),
    );
    let mut events: Vec<_> = events.into_iter().chain(tenant_events).collect();
    add_deleted_tenant_event(&mut events, &mut expected);
    add_taken_back_event(&mut events, &mut expected);
    add_verdict_void_events(&mut events, &mut expected);
    db.database
        .write(async |tx| {
            let read = Parts::default();
            for event in &events {
                handler.apply(tx, event, &read, None).await?;
            }
            Ok::<_, PublishError>(())
        })
        .await?;
    handler.committed(&db.database, &events).await?;
    bus.wake().await?;

    assert_eq!(
        message(&mut receiver).await?,
        LiveMessage::Hints(hints(expected)),
        "each view refreshes only the Core kinds its scopes received"
    );
    Ok(())
}

fn add_verdict_void_events(events: &mut Vec<Event>, expected: &mut ScopeKinds) {
    let tenant_id = Uuid::now_v7();
    let task_id = Uuid::now_v7();
    let space_id = Uuid::now_v7();
    let mut standalone = event("task.verdict_voided", Some(tenant_id), Utc::now());
    standalone.refs = Refs::builder()
        .space_id(Some(space_id))
        .record(Some(RecordRef::builder().kind("task").id(task_id).build()))
        .build();
    standalone
        .metadata
        .insert("request".into(), serde_json::json!(Uuid::now_v7()));
    events.push(standalone);
    expected.insert(
        Scope::Space {
            tenant_id,
            space_id,
        },
        ["requests".into(), "tasks".into()].into(),
    );
    expected.insert(
        Scope::LiveView {
            tenant_id,
            object_id: task_id,
        },
        ["requests".into(), "tasks".into()].into(),
    );

    let request_task = Uuid::now_v7();
    let mut requested = event("request.decision_voided", Some(tenant_id), Utc::now());
    requested.metadata.insert("kind".into(), "result".into());
    requested
        .metadata
        .insert("task_id".into(), serde_json::json!(request_task));
    events.push(requested);
    expected.insert(
        Scope::LiveView {
            tenant_id,
            object_id: request_task,
        },
        ["requests".into(), "tasks".into()].into(),
    );
}

fn add_deleted_tenant_event(
    events: &mut Vec<Event>,
    expected: &mut BTreeMap<Scope, BTreeSet<String>>,
) {
    let deleted_tenant = Uuid::now_v7();
    events.push(event("tenant.deleted", Some(deleted_tenant), Utc::now()));
    expected.insert(
        Scope::Tenant {
            tenant_id: deleted_tenant,
        },
        ["access".into(), "tenant".into()].into(),
    );
}

#[tokio::test]
async fn live_hint_consumer_rebuilds_skipped_hints_after_peer_drains() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let peer = if db.database.backend() == Backend::Postgres {
        db.bus()
    } else {
        bus.clone()
    };
    let mut receiver = peer.subscribe().await?;
    let bus = Arc::new(FaultingBus {
        bus,
        fault: BusFault::PeerDrain {
            peer,
            fail_next: AtomicBool::new(true),
        },
    });
    let wake = EventWake::default();
    let consumer = task_consumer(bus);
    register_positions(&db.database, from_ref(&consumer)).await?;
    let now = Utc::now();
    let (events, reconstructed) = skipped_events(now - TimeDelta::seconds(11));
    append(&db.database, wake.clone(), &events).await?;
    let runner = start_hints(&db, consumer, wake, now).await?;

    assert_eq!(
        message(&mut receiver).await?,
        LiveMessage::Hints(vec![Hint {
            scope: Scope::All,
            kinds: ["resync".to_owned()].into(),
        }]),
        "the committed skip covers page scopes outside the bounded list"
    );
    assert_eq!(
        message(&mut receiver).await?,
        LiveMessage::Hints(hints(reconstructed)),
        "the same holder recreates hints for the full range after a peer claimed the old rows"
    );
    runner.stop().await;
    Ok(())
}

#[tokio::test]
async fn live_hint_consumer_resync_preserves_bus_failure_sources() -> Result<()> {
    for cause in [ConnAcquireErr::ConnectionClosed, ConnAcquireErr::Timeout] {
        let error = live_resync_failure(BusFault::Publish(cause)).await?;
        assert_eq!(
            error
                .downcast_ref::<HandlerFailure>()
                .map(|failure| (failure.code, failure.step)),
            Some(("publish_unavailable", Some("replica"))),
            "recovery returns the bus's diagnostic"
        );
        assert!(
            error.chain().any(|source| matches!(
                source.downcast_ref::<DbErr>(),
                Some(DbErr::ConnectionAcquire(acquire)) if *acquire == cause
            )),
            "the caller can classify the original connection failure"
        );
        assert!(is_database_timeout(error.as_ref()), "{error:#}");
    }
    Ok(())
}

#[tokio::test]
async fn live_hint_consumer_resync_reports_transaction_deadline() -> Result<()> {
    let error = live_resync_failure(BusFault::PendingPublish).await?;
    assert!(
        error.is::<DatabaseTimeout>() && is_database_timeout(error.as_ref()),
        "exceeding the transaction's own deadline is a runtime timeout"
    );
    Ok(())
}

#[tokio::test]
async fn live_hint_consumer_resyncs_all_when_skip_exceeds_bound() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let mut receiver = bus.subscribe().await?;
    let consumer = task_consumer(bus.clone());
    let handler = consumer
        .after_commit()
        .context("the consumer reads the log")?;
    db.database
        .write(async |tx| {
            handler.skipped(tx, &EventScopes::TooMany).await?;
            Ok::<_, PublishError>(())
        })
        .await?;
    handler.committed(&db.database, &[]).await?;
    bus.wake().await?;

    assert_eq!(
        message(&mut receiver).await?,
        LiveMessage::Hints(vec![Hint {
            scope: Scope::All,
            kinds: ["resync".to_owned()].into(),
        }]),
        "an incomplete scope list reaches every stream"
    );
    Ok(())
}

#[tokio::test]
async fn live_hint_consumer_publishes_scoped_hint_when_event_records_earlier_time() -> Result<()> {
    let db = test_database().await?;
    let bus = db.bus();
    let wake = EventWake::default();
    let mut receiver = bus.subscribe().await?;
    let tenant_id = Uuid::now_v7();
    let now = Utc::now();
    let created = event("task.created", Some(tenant_id), now - TimeDelta::hours(1));
    let runner = run_hints(&db, bus, wake.clone(), now).await?;
    append(&db.database, wake, &[created]).await?;

    let published = message(&mut receiver).await?;
    runner.stop().await;

    let scoped = [(Scope::Tenant { tenant_id }, ["tasks".into()].into())].into();
    assert_eq!(published, LiveMessage::Hints(hints(scoped)));
    Ok(())
}

pub async fn append(database: &Database, wake: EventWake, events: &[Event]) -> Result<()> {
    let log = EventLog::new(Vec::new(), wake);
    Ok(database
        .write(async |tx| log.append(tx, events).await)
        .await?)
}

pub fn event(kind: &str, tenant: Option<Uuid>, at: DateTime<Utc>) -> Event {
    Event::builder()
        .id(Uuid::now_v7())
        .kind(kind)
        .schema_version(1_i16)
        .operation("CreateRecord")
        .occurred_at(at)
        .tenant_id(tenant)
        .account_id(tenant.is_none().then(Uuid::now_v7))
        .build()
}

/// An event waiting since `at`: a skip reads the age from the ID.
pub fn backlog_event(kind: &str, tenant: Option<Uuid>, at: DateTime<Utc>) -> Event {
    let seconds = at.timestamp().unsigned_abs();
    let time = Timestamp::from_unix(NoContext, seconds, at.timestamp_subsec_nanos());
    let mut waiting = event(kind, tenant, at);
    waiting.id = Uuid::new_v7(time);
    waiting
}

pub async fn run_hints(
    db: &TestDatabase,
    bus: Arc<dyn LiveBus>,
    wake: EventWake,
    now: DateTime<Utc>,
) -> Result<RunningJobs> {
    let consumer = task_consumer(bus);
    register_positions(&db.database, from_ref(&consumer)).await?;
    start_hints(db, consumer, wake, now).await
}

type ScopeKinds = BTreeMap<Scope, BTreeSet<String>>;

struct FixedClock(SystemTime);

impl Clock for FixedClock {
    fn now(&self) -> SystemTime {
        self.0
    }
}

enum BusFault {
    PeerDrain {
        peer: Arc<dyn LiveBus>,
        fail_next: AtomicBool,
    },
    PendingPublish,
    Publish(ConnAcquireErr),
}

struct FaultingBus {
    bus: Arc<dyn LiveBus>,
    fault: BusFault,
}

impl LiveBus for FaultingBus {
    fn capabilities(&self) -> LiveBusCapabilities {
        self.bus.capabilities()
    }

    fn publish<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        hints: &'a [Hint],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.bus.publish(tx, hints).await?;
            match self.fault {
                BusFault::PeerDrain { .. } => Ok(()),
                BusFault::PendingPublish => pending().await,
                BusFault::Publish(acquire) => Err(anyhow::Error::new(DbErr::ConnectionAcquire(
                    acquire,
                ))
                .context(HandlerFailure {
                    code: "publish_unavailable",
                    step: Some("replica"),
                })),
            }
        })
    }

    fn drain<'a>(&'a self, database: &'a Database, age: Duration) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let BusFault::PeerDrain { peer, fail_next } = &self.fault
                && fail_next.swap(false, Ordering::SeqCst)
            {
                peer.drain(database, age).await?;
                bail!("publication failed after the peer drained the committed outbox");
            }
            self.bus.drain(database, age).await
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

async fn live_resync_failure(fault: BusFault) -> Result<anyhow::Error> {
    let db = test_database().await?;
    let bus = db.bus();
    let mut receiver = bus.subscribe().await?;
    let consumer = task_consumer(Arc::new(FaultingBus {
        bus: bus.clone(),
        fault,
    }));
    let handler = consumer
        .after_commit()
        .context("the consumer reads the log")?;
    let created = event("task.created", Some(Uuid::now_v7()), Utc::now());

    let error = handler
        .resync(&db.database, from_ref(&created))
        .await
        .err()
        .context("the recovery write was interrupted")?;
    bus.drain(&db.database, Duration::ZERO).await?;
    bus.wake().await?;
    assert_eq!(
        message(&mut receiver).await?,
        LiveMessage::Wake,
        "partial recovery hints roll back before a peer can drain them"
    );
    Ok(error)
}

fn hints(scopes: ScopeKinds) -> Vec<Hint> {
    scopes
        .into_iter()
        .map(|(scope, kinds)| Hint { scope, kinds })
        .collect()
}

/// A held Not me's event wakes the holder's account, which differs from the acting person.
fn held_event(
    (kind, tenant_id, space_id): (&str, Uuid, Uuid),
    now: DateTime<Utc>,
) -> (Event, Scope) {
    let account_id = Uuid::now_v7();
    let mut held = event(kind, Some(tenant_id), now);
    held.refs = Refs::builder().space_id(Some(space_id)).build();
    held.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(Uuid::now_v7())
            .channel(ActorChannel::Web)
            .build(),
    );
    held.metadata
        .insert(HOLDER_ACCOUNT_ID.into(), account_id.to_string().into());
    (held, Scope::Account { account_id })
}

fn scoped_events(tenant_id: Uuid, now: DateTime<Utc>) -> ([Event; 7], ScopeKinds) {
    let space_id = Uuid::now_v7();
    let goal_id = Uuid::now_v7();
    let task_id = Uuid::now_v7();
    let goal = RecordRef::builder().kind("goal").id(goal_id).build();
    let task = RecordRef::builder().kind("task").id(task_id).build();
    let mut comment = event("comment.created", Some(tenant_id), now);
    comment.refs = Refs::builder()
        .outermost(Some(goal))
        .record(Some(task.clone()))
        .space_id(Some(space_id))
        .build();
    let mut file = event("file.created", Some(tenant_id), now);
    file.refs = Refs::builder().record(Some(task.clone())).build();
    let mut member = event("member.created", Some(tenant_id), now);
    member.refs = Refs::builder()
        .record(Some(task))
        .outermost(Some(
            RecordRef::builder().kind("space").id(space_id).build(),
        ))
        .space_id(Some(space_id))
        .build();
    let account_id = Uuid::now_v7();
    let mut account = event("account.deleted", None, now);
    account.account_id = Some(account_id);
    let mut opened = event("request.opened", Some(tenant_id), now);
    opened.refs = Refs::builder().space_id(Some(space_id)).build();
    let (held, holder) = held_event(("request.held", tenant_id, space_id), now);
    let taken = ("request.hold_taken_back", tenant_id, space_id);
    let (taken_back, taker) = held_event(taken, now);
    let expected = [
        (holder, ["requests".into()].into()),
        (taker, ["requests".into()].into()),
        (
            Scope::Space {
                tenant_id,
                space_id,
            },
            ["comments".into(), "members".into()].into(),
        ),
        (
            Scope::LiveView {
                tenant_id,
                object_id: goal_id,
            },
            ["comments".into()].into(),
        ),
        (
            Scope::LiveView {
                tenant_id,
                object_id: task_id,
            },
            ["files".into()].into(),
        ),
        (Scope::Account { account_id }, ["account".into()].into()),
    ]
    .into();
    (
        [comment, file, member, account, opened, held, taken_back],
        expected,
    )
}

fn skipped_events(now: DateTime<Utc>) -> ([Event; 3], ScopeKinds) {
    let tenant_id = Uuid::now_v7();
    let space_id = Uuid::now_v7();
    let object_id = Uuid::now_v7();
    let account_id = Uuid::now_v7();
    let mut ignored = backlog_event("host.changed", Some(tenant_id), now);
    ignored.refs = Refs::builder()
        .space_id(Some(space_id))
        .outermost(Some(
            RecordRef::builder().kind("task").id(object_id).build(),
        ))
        .build();
    let mut unsupported = backlog_event("task.created", Some(tenant_id), now);
    unsupported.schema_version = 2;
    let mut account = backlog_event("account.deleted", None, now);
    account.account_id = Some(account_id);
    let recovered = [
        Scope::Space {
            tenant_id,
            space_id,
        },
        Scope::Tenant { tenant_id },
        Scope::LiveView {
            tenant_id,
            object_id,
        },
        Scope::Account { account_id },
    ]
    .into_iter()
    .map(|scope| (scope, ["resync".into()].into()))
    .collect();
    ([ignored, unsupported, account], recovered)
}

async fn start_hints(
    db: &TestDatabase,
    consumer: Arc<dyn ChangeConsumer>,
    wake: EventWake,
    now: DateTime<Utc>,
) -> Result<RunningJobs> {
    let job = LogConsumerJob::new(consumer, wake, Arc::new(FixedClock(now.into())))?;
    Ok(JobRunner::start(db.runner_settings(), vec![Arc::new(job)]).await?)
}

fn task_consumer(bus: Arc<dyn LiveBus>) -> Arc<dyn ChangeConsumer> {
    Arc::new(LiveHintConsumer::new(
        bus,
        BTreeMap::from([("task.created".into(), vec![1])]),
        Settings::default().reload_after,
    ))
}

fn add_taken_back_event(events: &mut Vec<Event>, expected: &mut BTreeMap<Scope, BTreeSet<String>>) {
    let tenant = Uuid::now_v7();
    events.push(event("knowledge.taken_back", Some(tenant), Utc::now()));
    expected.insert(
        Scope::Tenant { tenant_id: tenant },
        ["knowledge".into(), "requests".into()].into(),
    );
}
