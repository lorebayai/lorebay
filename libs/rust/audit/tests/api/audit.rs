use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use futures_util::future::BoxFuture;
use lorebay_audit::{
    AUDIT_CONSUMER, AUDIT_LOG_EXPORTED_KIND, AuditConsumer, AuditEntry, AuditGate, AuditQuery,
    AuditRetention, event_kinds as audit_event_kinds, list_audit_entries, retention_rules,
};
use lorebay_core::{
    APPLY_FAILED, Actor, ActorChannel, ActorKind, Applied, ChangeConsumer, Event, EventLog,
    EventWake, FactName, HandlerFailure, HandlerVersion, Hint, LogHandler, Position, RecordRef,
    Refs, Scope, Start, keep_moment_facts, parked_events, read_events, register_positions,
};
use lorebay_database::{Database, WriteError, is_database_timeout};
use lorebay_jobs::{JobRunner, LeaseKey, jobs};
use lorebay_storage::{Scope as StorageScope, ScopeKind};
use lorebay_types::{Parts, SystemClock};
use sea_orm::{ConnAcquireErr, DatabaseExecutor, DatabaseTransaction, DbErr};
use serde_json::json;
use tokio::time::timeout;
use uuid::Uuid;

use crate::helpers::{
    FixedGate, TestDatabase, WAIT, append, audit_facts_through_retention, event, eventually,
    harbor_names, tenant_audit_entries, test_database,
};
use crate::recording_bus::RecordingBus;

#[tokio::test]
async fn recorded_audit_entry_hints_its_tenant() -> Result<()> {
    let fixture = test_database().await?;
    let database = &fixture.database;
    let tenant = Uuid::now_v7();
    let recording = Arc::new(RecordingBus::new(database).await?);
    let consumer = Arc::new(
        AuditConsumer::new(
            Arc::new(FixedGate([tenant].into())),
            BTreeMap::from([("task.created".into(), vec![1])]),
            AuditRetention::default(),
        )
        .with_bus(recording.clone()),
    );
    let registered: Arc<dyn ChangeConsumer> = consumer.clone();
    register_positions(database, from_ref(&registered)).await?;
    let wake = EventWake::default();
    let created = event("task.created", "CreateTask", Some(tenant), Utc::now());
    let positioned = append_positioned(database, wake.clone(), &created).await?;
    let created = &positioned;
    assert_audit_rollback(database, consumer.as_ref(), created, &recording, tenant).await?;

    let runner = fixture.run(registered, wake, Utc::now()).await?;
    let delivered = eventually(Duration::from_secs(3), async || {
        recording
            .delivered()
            .is_ok_and(|batches| !batches.is_empty())
    })
    .await;
    runner.stop().await;
    delivered.context("a recorded change is due on open audit pages within three seconds")?;
    assert_eq!(
        recording.delivered()?,
        [vec![audit_hint(tenant, "audit")]],
        "drain sees the committed hint for the tenant that owns the audit entry"
    );
    assert_audit_duplicate(database, consumer.as_ref(), created, &recording, tenant).await
}

#[tokio::test]
async fn audit_entry_holds_moment_facts() -> Result<()> {
    let fixture = test_database().await?;
    let database = &fixture.database;
    let tenant = Uuid::now_v7();
    let at = DateTime::from_timestamp(1_800_000_000, 0).context("a valid time")?;
    let consumer: Arc<dyn ChangeConsumer> = Arc::new(AuditConsumer::new(
        Arc::new(FixedGate([tenant].into())),
        BTreeMap::from([("task.created".into(), vec![1])]),
        AuditRetention::default(),
    ));
    register_positions(database, from_ref(&consumer)).await?;
    let wake = EventWake::default();
    let created = event("task.created", "CreateTask", Some(tenant), at);
    let names = harbor_names();
    let kept_names: BTreeMap<_, _> = names
        .iter()
        .map(|(id, name)| {
            (
                *id,
                FactName {
                    name: name.clone(),
                    scopes: vec![StorageScope {
                        kind: ScopeKind::Record,
                        id: *id,
                    }],
                },
            )
        })
        .collect();
    let log = EventLog::new(Vec::new(), wake.clone());
    database
        .write(async |tx| {
            keep_moment_facts(tx, &created, &kept_names)
                .await
                .map_err(io::Error::other)?;
            log.append(tx, from_ref(&created))
                .await
                .map_err(io::Error::other)
        })
        .await?;

    assert_eq!(
        audit_facts_through_retention(&fixture, consumer, wake, &created, tenant).await?,
        HashMap::from([(created.id, names)]),
        "an audit entry keeps its moment's names after event retention deletes the event"
    );
    Ok(())
}

#[tokio::test]
async fn audit_rebuilds_hints_from_stored_entries_after_peer_drains() -> Result<()> {
    let fixture = test_database().await?;
    let database = &fixture.database;
    let tenant = Uuid::now_v7();
    let denied = Uuid::now_v7();
    let at = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
    let gate = Arc::new(TimedGate::new(tenant, at));
    let recording = Arc::new(RecordingBus::new(database).await?);
    recording.fail_next_drain(Database::connect(&fixture.options).await?)?;
    let consumer: Arc<dyn ChangeConsumer> = Arc::new(
        AuditConsumer::new(
            gate.clone(),
            BTreeMap::from([
                ("account.deleted".into(), vec![1]),
                ("task.created".into(), vec![1]),
            ]),
            AuditRetention::default(),
        )
        .with_bus(recording.clone()),
    );
    register_positions(database, from_ref(&consumer)).await?;
    let wake = EventWake::default();
    let accepted = [
        event("task.created", "CreateTask", Some(tenant), at),
        event("task.created", "CreateTask", Some(tenant), at),
    ];
    let events = [
        accepted[0].clone(),
        event("task.created", "CreateTask", Some(denied), at),
        event("space.created", "CreateSpace", Some(Uuid::now_v7()), at),
        event("account.deleted", "DeleteAccount", None, at),
        accepted[1].clone(),
    ];
    append(database, wake.clone(), &events).await?;
    let runner = fixture.run(consumer, wake, Utc::now()).await?;
    let recovered = eventually(WAIT, async || {
        recording
            .delivered()
            .is_ok_and(|batches| batches.len() >= 2)
    })
    .await;
    runner.stop().await;
    recovered
        .context("the current holder recovers missing publication with an empty old outbox")?;

    assert_eq!(
        recording.delivered()?,
        [
            vec![audit_hint(tenant, "audit"); 2],
            vec![audit_hint(tenant, "resync")]
        ],
        "recovery names only tenants with stored entries and deduplicates their resyncs"
    );
    assert!(recording.pending(database).await?.is_empty());
    let decisions = BTreeSet::from([(tenant, at), (denied, at)]);
    assert!(
        gate.calls()?.into_iter().eq(decisions),
        "recovery does not ask today's gate to reconstruct history"
    );
    let entries = tenant_audit_entries(database.connection(), tenant, 10).await?;
    assert_eq!(entry_ids(&entries), [accepted[1].id, accepted[0].id]);
    Ok(())
}

#[tokio::test]
async fn audit_resync_preserves_bus_failure_sources() -> Result<()> {
    let fixture = test_database().await?;
    let database = &fixture.database;
    let tenant = Uuid::now_v7();
    let recording = Arc::new(RecordingBus::new(database).await?);
    let consumer = Arc::new(
        AuditConsumer::new(
            Arc::new(FixedGate([tenant].into())),
            BTreeMap::from([("task.created".into(), vec![1])]),
            AuditRetention::default(),
        )
        .with_bus(recording.clone()),
    );
    let created = event("task.created", "CreateTask", Some(tenant), Utc::now());
    project(
        &fixture,
        consumer.clone(),
        from_ref(&created),
        tenant,
        created.id,
    )
    .await?;
    let positioned = read_events(database.connection(), Position::START, 1).await?;
    for cause in [ConnAcquireErr::ConnectionClosed, ConnAcquireErr::Timeout] {
        assert_audit_resync_failure(consumer.as_ref(), database, &recording, &positioned, cause)
            .await?;
    }
    Ok(())
}

#[tokio::test]
async fn audit_records_only_tenants_with_audit_on() -> Result<()> {
    let fixture = test_database().await?;
    let tenant_a = Uuid::now_v7();
    let tenant_b = Uuid::now_v7();
    let consumer = Arc::new(AuditConsumer::new(
        Arc::new(FixedGate([tenant_a].into())),
        BTreeMap::from([
            ("task.created".into(), vec![1]),
            ("task.deleted".into(), vec![1]),
        ]),
        AuditRetention::default(),
    ));
    let at = Utc::now()
        .with_nanosecond(0)
        .context("the fixture uses whole seconds")?;
    let created = attributed_task(tenant_a, at);
    let events = [
        created.clone(),
        event("task.created", "CreateTask", Some(tenant_b), at),
        event("account.deleted", "DeleteAccount", None, at),
        event("space.created", "CreateSpace", Some(tenant_a), at),
    ];
    let entries = project(&fixture, consumer, &events, tenant_a, created.id).await?;
    assert_eq!(
        entries.len(),
        1,
        "only the registered event from the enabled tenant is recorded"
    );
    assert_created_entry(&entries[0], &created)?;
    assert!(
        tenant_audit_entries(fixture.database.connection(), tenant_b, 10)
            .await?
            .is_empty(),
        "tenants with audit off have no entries for their events"
    );
    Ok(())
}

#[tokio::test]
async fn audit_records_events_enabled_at_occurrence() -> Result<()> {
    let fixture = test_database().await?;
    let tenant = Uuid::now_v7();
    let enabled_at = DateTime::from_timestamp(1_800_000_000, 0).unwrap();
    let disabled_at = enabled_at - TimeDelta::seconds(1);
    let latest = enabled_at + TimeDelta::seconds(1);
    let version_deleted_at = latest + TimeDelta::seconds(1);
    let gate = Arc::new(TimedGate::new(tenant, enabled_at));
    let consumer = Arc::new(AuditConsumer::new(
        gate.clone(),
        BTreeMap::from([
            ("account.deleted".into(), vec![1]),
            ("extension.task.deleted".into(), vec![1]),
            ("file.version_deleted".into(), vec![1]),
            ("task.created".into(), vec![1]),
        ]),
        AuditRetention::default(),
    ));
    let target = RecordRef::builder().kind("task").id(Uuid::now_v7()).build();
    let mut deleted = event(
        "extension.task.deleted",
        "DeleteTask",
        Some(tenant),
        enabled_at,
    );
    deleted.refs = Refs::builder().outermost(Some(target.clone())).build();
    let newer = event("task.created", "CreateTask", Some(tenant), latest);
    let newest = event("task.created", "CreateTask", Some(tenant), latest);
    let events = [
        event("task.created", "CreateTask", Some(tenant), disabled_at),
        event("task.created", "CreateTask", Some(tenant), disabled_at),
        event("account.deleted", "DeleteAccount", None, latest),
        newest.clone(),
        newer.clone(),
        event(
            "file.version_deleted",
            "DeleteVersion",
            Some(tenant),
            version_deleted_at,
        ),
        deleted.clone(),
    ];
    let entries = project(&fixture, consumer.clone(), &events, tenant, deleted.id).await?;
    let expected = [newest.id.max(newer.id), newest.id.min(newer.id), deleted.id];
    assert_eq!(
        entry_ids(&entries),
        expected,
        "the audit log preserves entitled history in newest-first order"
    );
    assert_deletion(&entries[2], &target);
    assert_eq!(
        gate.calls()?,
        [
            (tenant, disabled_at),
            (tenant, enabled_at),
            (tenant, latest)
        ],
        "one entitlement decision covers every event at the same tenant and time, and a version deletion without the Owner fact needs none"
    );
    assert_replay_and_limit(&fixture.database, consumer.as_ref(), tenant, expected).await
}

#[tokio::test]
async fn audit_parks_events_with_host_gate_diagnostics() -> Result<()> {
    let fixture = test_database().await?;
    let tenant = Uuid::now_v7();
    let rejected_at = Utc::now().with_nanosecond(0).unwrap();
    let plain_failure_at = rejected_at + TimeDelta::seconds(1);
    let consumer = Arc::new(AuditConsumer::new(
        Arc::new(RejectingGate {
            rejected_at,
            plain_failure_at,
        }),
        BTreeMap::from([("task.created".into(), vec![1])]),
        AuditRetention::default(),
    ));
    let rejected = event("task.created", "CreateTask", Some(tenant), rejected_at);
    let plain = event("task.created", "CreateTask", Some(tenant), plain_failure_at);
    let accepted = event(
        "task.created",
        "CreateTask",
        Some(tenant),
        plain_failure_at + TimeDelta::seconds(1),
    );
    let expected = [
        (rejected.id, "invalid_entitlement:lookup", None),
        (plain.id, "apply_failed", None),
    ];
    let accepted_id = accepted.id;
    let entries = project(
        &fixture,
        consumer,
        &[rejected, plain, accepted],
        tenant,
        accepted_id,
    )
    .await?;
    assert_eq!(
        entry_ids(&entries),
        [accepted_id],
        "rejected decisions leave no audit entries and later work continues"
    );
    let parked = parked_events(fixture.database.connection(), AUDIT_CONSUMER).await?;
    let diagnostics: Vec<_> = parked
        .iter()
        .map(|row| (row.event_id, row.error.as_str(), row.applied_at))
        .collect();
    assert_eq!(
        diagnostics, expected,
        "a Host diagnostic survives parking and a plain gate error uses the standard fallback"
    );
    Ok(())
}

#[tokio::test]
async fn audit_retention_deletes_entries_past_occurrence_window() -> Result<()> {
    let fixture = test_database().await?;
    let tenant = Uuid::now_v7();
    let consumer = Arc::new(AuditConsumer::new(
        Arc::new(FixedGate([tenant].into())),
        BTreeMap::from([("task.created".into(), vec![1])]),
        AuditRetention::default(),
    ));
    let now = Utc::now();
    let aged = |age| event("task.created", "CreateTask", Some(tenant), now - age);
    let mut events = vec![aged(TimeDelta::days(401)), aged(TimeDelta::days(399))];
    events.extend(
        (0..32)
            .rev()
            .map(|seconds| aged(TimeDelta::seconds(seconds))),
    );
    let expected: Vec<_> = events.iter().rev().map(|event| event.id).collect();
    project(&fixture, consumer, &events, tenant, expected[0]).await?;

    let connection = fixture.database.connection();
    assert_eq!(
        entry_ids(&tenant_audit_entries(connection, tenant, u64::MAX).await?),
        expected,
        "events on both sides of the retention window were recorded together"
    );

    let survivors = &expected[..expected.len() - 1];
    let runner = JobRunner::start(
        fixture.runner_settings(),
        jobs(
            retention_rules(AuditRetention::default()),
            Arc::new(SystemClock),
        ),
    )
    .await?;
    let swept = eventually(WAIT, async || {
        tenant_audit_entries(connection, tenant, u64::MAX)
            .await
            .is_ok_and(|entries| entry_ids(&entries) == survivors)
    })
    .await;
    runner.stop().await;
    swept.context(
        "retention waits for the occurrence window even when every entry was just recorded",
    )?;
    assert_eq!(
        entry_ids(&tenant_audit_entries(connection, tenant, u64::MAX).await?),
        survivors,
        "the sweep removes only the expired event and keeps the rest of the timeline"
    );
    Ok(())
}

#[derive(Default)]
struct AppendedEvent(Mutex<Option<Event>>);

impl ChangeConsumer for AppendedEvent {
    fn name(&self) -> &str {
        "audit_fixture_append"
    }

    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            *self
                .0
                .lock()
                .map_err(|error| anyhow!("audit fixture append lock: {error}"))? =
                events.first().cloned();
            Ok(())
        })
    }
}

async fn append_positioned(database: &Database, wake: EventWake, event: &Event) -> Result<Event> {
    let appended = Arc::new(AppendedEvent::default());
    // An older Postgres transaction can keep a committed append outside the log's readable prefix.
    let log = EventLog::new(vec![appended.clone()], wake);
    database
        .write(async |transaction| log.append(transaction, from_ref(event)).await)
        .await?;
    appended
        .0
        .lock()
        .map_err(|error| anyhow!("audit fixture append lock: {error}"))?
        .take()
        .context("the in-write consumer received the positioned event")
}

async fn assert_audit_resync_failure(
    handler: &dyn LogHandler,
    database: &Database,
    recording: &RecordingBus,
    positioned: &[Event],
    cause: ConnAcquireErr,
) -> Result<()> {
    recording.fail_next_publish(anyhow::Error::new(DbErr::ConnectionAcquire(cause)).context(
        HandlerFailure {
            code: "publish_unavailable",
            step: Some("replica"),
        },
    ))?;

    let error = handler
        .resync(database, positioned)
        .await
        .err()
        .context("the bus failed the recovery write")?;
    assert_eq!(
        error
            .downcast_ref::<HandlerFailure>()
            .map(|failure| (failure.code, failure.step)),
        Some(("publish_unavailable", Some("replica"))),
        "the bus's diagnostic survives the recovery transaction"
    );
    assert!(
        error.chain().any(|source| matches!(
            source.downcast_ref::<DbErr>(),
            Some(DbErr::ConnectionAcquire(acquire)) if *acquire == cause
        )),
        "the connection failure remains identifiable as an outage"
    );
    assert_eq!(
        is_database_timeout(error.as_ref()),
        cause == ConnAcquireErr::Timeout,
        "the pool timeout remains distinguishable from a closed connection"
    );
    assert!(
        recording.pending(database).await?.is_empty(),
        "the failed recovery transaction exposes no partial hints"
    );
    Ok(())
}

async fn assert_audit_rollback(
    database: &Database,
    handler: &dyn LogHandler,
    event: &Event,
    recording: &RecordingBus,
    tenant: Uuid,
) -> Result<()> {
    let parts = handler.read(database, from_ref(event)).await?;
    let rolled_back = database
        .write(async |tx| {
            handler
                .apply(tx, event, &parts, None)
                .await
                .map_err(io::Error::other)?;
            Err::<(), _>(io::Error::other("rollback after applying the audit entry"))
        })
        .await;
    assert!(
        matches!(rolled_back, Err(WriteError::Operation(error)) if error.to_string() == "rollback after applying the audit entry")
    );
    assert!(
        tenant_audit_entries(database.connection(), tenant, 10)
            .await?
            .is_empty()
            && recording.pending(database).await?.is_empty()
            && recording.delivered()?.is_empty(),
        "the projection and its hint roll back together"
    );
    Ok(())
}

async fn assert_audit_duplicate(
    database: &Database,
    handler: &dyn LogHandler,
    event: &Event,
    recording: &RecordingBus,
    tenant: Uuid,
) -> Result<()> {
    let parts = handler.read(database, from_ref(event)).await?;
    database
        .write(async |tx| {
            handler
                .apply(tx, event, &parts, None)
                .await
                .map_err(io::Error::other)
        })
        .await?;
    assert!(
        recording.pending(database).await?.is_empty(),
        "an idempotent audit replay queues no ordinary hint"
    );
    handler.committed(database, from_ref(event)).await?;
    assert_eq!(
        recording.delivered()?.len(),
        1,
        "an audit batch that publishes no hints skips draining the live bus"
    );
    assert_eq!(
        entry_ids(&tenant_audit_entries(database.connection(), tenant, 10).await?),
        [event.id],
        "the original entry remains visible"
    );
    Ok(())
}

fn audit_hint(tenant_id: Uuid, kind: &str) -> Hint {
    Hint {
        scope: Scope::Tenant { tenant_id },
        kinds: [kind.to_owned()].into(),
    }
}

fn assert_created_entry(entry: &AuditEntry, event: &Event) -> Result<()> {
    let target = event
        .refs
        .record
        .as_ref()
        .context("a task event names its record")?;
    assert_eq!(
        (
            entry.event_id,
            Some(entry.tenant_id),
            entry.kind.as_str(),
            entry.occurred_at
        ),
        (
            event.id,
            event.tenant_id,
            event.kind.as_str(),
            event.occurred_at
        ),
        "an audit entry identifies the original change and its time"
    );
    assert_eq!(
        (
            entry.target_kind.as_deref(),
            entry.target_id,
            &entry.target_key,
            &entry.target_token,
            entry.space_id
        ),
        (
            Some(target.kind.as_str()),
            Some(target.id),
            &target.key,
            &target.token,
            event.refs.space_id
        ),
        "audit reads locate the changed record within its space"
    );
    assert_eq!(
        entry.codes,
        BTreeMap::from([("role".into(), "owner".into())]),
        "the role code is retained independently of routing flags"
    );
    assert!(
        !entry.is_deletion,
        "creation leaves the audit target available"
    );
    assert_mcp_actor(entry, event)
}

fn assert_deletion(entry: &AuditEntry, target: &RecordRef) {
    assert!(
        entry.is_deletion,
        "host event prefixes preserve the deletion action"
    );
    assert_eq!(
        (
            entry.target_kind.as_deref(),
            entry.target_id,
            entry.actor_kind.as_ref()
        ),
        (Some(target.kind.as_str()), Some(target.id), None),
        "a deletion can name its outermost record without attributing a person"
    );
}

fn assert_mcp_actor(entry: &AuditEntry, event: &Event) -> Result<()> {
    let actor = event
        .actor
        .as_ref()
        .context("an attributed task has an actor")?;
    assert_eq!(
        (
            &entry.actor_kind,
            entry.actor_person_id,
            entry.actor_agent_id,
            entry.actor_sign_in_id,
            entry.actor_token_id,
            &entry.actor_channel
        ),
        (
            &Some(ActorKind::Agent),
            Some(actor.person_id),
            actor.agent_id,
            actor.sign_in_id,
            actor.token_id,
            &Some(ActorChannel::Mcp)
        ),
        "the audit entry attributes an agent's call to its sponsor, connection and token"
    );
    Ok(())
}

async fn assert_replay_and_limit(
    database: &Database,
    handler: &dyn LogHandler,
    tenant: Uuid,
    expected: [Uuid; 3],
) -> Result<()> {
    let connection = database.connection();
    let events = read_events(connection, Position::START, 10).await?;
    let event = events
        .iter()
        .find(|event| event.id == expected[2])
        .context("the deletion is in the event log")?;
    let result = database
        .write(async |transaction| {
            Ok::<_, io::Error>(
                handler
                    .apply(transaction, event, &Parts::default(), None)
                    .await,
            )
        })
        .await?;
    let outcome = result.map_err(|error| {
        error
            .downcast_ref::<HandlerFailure>()
            .map(|failure| (failure.code, failure.step))
    });
    assert_eq!(
        outcome,
        Err(Some((APPLY_FAILED, None))),
        "a tenant replay requires a gate decision to distinguish incomplete input from audit being off"
    );
    assert_eq!(
        entry_ids(&tenant_audit_entries(connection, tenant, u64::MAX).await?),
        expected,
        "rejecting incomplete replay data preserves the audit trail"
    );

    let parts = handler.read(database, from_ref(event)).await?;
    let result = database
        .write(async |transaction| {
            handler
                .apply(transaction, event, &parts, None)
                .await
                .map_err(io::Error::other)
        })
        .await?;
    assert_eq!(
        result,
        Applied::Done,
        "a replay completes when its audit entry already exists"
    );
    assert_eq!(
        entry_ids(&tenant_audit_entries(connection, tenant, u64::MAX).await?),
        expected,
        "reprocessing the same event leaves the timeline intact"
    );
    assert_eq!(
        entry_ids(&tenant_audit_entries(connection, tenant, 1).await?),
        expected[..1],
        "a bounded audit read keeps the newest entries first"
    );
    assert_tied_cursor_pagination(connection, tenant, expected).await
}

async fn assert_tied_cursor_pagination(
    connection: &sea_orm::DatabaseConnection,
    tenant: Uuid,
    expected: [Uuid; 3],
) -> Result<()> {
    let mut cursor = None;
    let mut walked = Vec::new();
    for expected_id in expected {
        let page = list_audit_entries(
            connection,
            &AuditQuery::builder()
                .tenant_id(tenant)
                .after(cursor)
                .limit(1_u64)
                .build(),
        )
        .await?;
        assert_eq!(entry_ids(&page.items), [expected_id]);
        walked.extend(entry_ids(&page.items));
        cursor = page.next;
    }
    assert_eq!(walked, expected, "keyset pagination preserves tied order");
    assert!(cursor.is_none(), "final tied-time page ends with no cursor");
    Ok(())
}

struct PreviousVersionConsumer(AuditConsumer);

impl ChangeConsumer for PreviousVersionConsumer {
    fn name(&self) -> &str {
        self.0.name()
    }

    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        self.0.in_write(transaction, events)
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for PreviousVersionConsumer {
    fn handler_version(&self) -> HandlerVersion {
        HandlerVersion::builder().library(5).host(0).build()
    }

    fn lease_key(&self) -> LeaseKey {
        LogHandler::lease_key(&self.0)
    }

    fn start(&self) -> Start {
        LogHandler::start(&self.0)
    }

    fn versions(&self, kind: &str) -> Option<&[i16]> {
        LogHandler::versions(&self.0, kind)
    }

    fn read<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        LogHandler::read(&self.0, database, events)
    }

    fn apply<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        event: &'a Event,
        parts: &'a Parts,
        owner: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        LogHandler::apply(&self.0, transaction, event, parts, owner)
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        LogHandler::committed(&self.0, database, events)
    }

    fn resync<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        LogHandler::resync(&self.0, database, events)
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn previous_handler_version_takeover_preserves_export_for_current_consumer() -> Result<()> {
    let fixture = test_database().await?;
    let tenant = Uuid::now_v7();
    let gate: Arc<dyn AuditGate> = Arc::new(FixedGate([tenant].into()));
    let mut current_kinds = BTreeMap::from([("task.created".into(), vec![1])]);
    current_kinds.extend(audit_event_kinds());
    let current = Arc::new(AuditConsumer::new(
        gate.clone(),
        current_kinds,
        AuditRetention::default(),
    ));
    let previous = Arc::new(PreviousVersionConsumer(AuditConsumer::new(
        gate,
        BTreeMap::from([("task.created".into(), vec![1])]),
        AuditRetention::default(),
    )));
    let wake = EventWake::default();
    let initial = event("task.created", "CreateTask", Some(tenant), Utc::now());
    let registered: Arc<dyn ChangeConsumer> = current.clone();
    register_positions(&fixture.database, from_ref(&registered)).await?;
    append(&fixture.database, wake.clone(), from_ref(&initial)).await?;
    let runner = fixture
        .run(current.clone(), wake.clone(), Utc::now())
        .await?;
    eventually(WAIT, async || {
        tenant_audit_entries(fixture.database.connection(), tenant, 10)
            .await
            .is_ok_and(|entries| entries.iter().any(|entry| entry.event_id == initial.id))
    })
    .await?;
    runner.stop().await;

    let person_id = Uuid::now_v7();
    let token_id = Uuid::now_v7();
    let exported = exported_audit_event(tenant, person_id, token_id);
    append(&fixture.database, wake.clone(), from_ref(&exported)).await?;

    let (old_runner, old_finished) = fixture
        .run_observed(previous, wake.clone(), Utc::now())
        .await?;
    timeout(WAIT, old_finished.notified())
        .await
        .context("old handler runs and observes version 6 fence")?;
    old_runner.stop().await;

    let resumed = fixture.run(current, wake, Utc::now()).await?;
    // Another scenario's transaction on the shared Postgres server can hold back the audit projection.
    let found = timeout(
        Duration::from_secs(60),
        eventually(Duration::from_secs(60), async || {
            tenant_audit_entries(fixture.database.connection(), tenant, 10)
                .await
                .is_ok_and(|entries| {
                    entries
                        .iter()
                        .filter(|entry| entry.event_id == exported.id)
                        .count()
                        == 1
                })
        }),
    )
    .await;
    resumed.stop().await;
    found.context("current handler recovers export after old handler takeover")??;
    assert_exported_entry(&fixture, tenant, exported.id, person_id, token_id).await
}

fn exported_audit_event(tenant: Uuid, person_id: Uuid, token_id: Uuid) -> Event {
    let mut exported = event(
        AUDIT_LOG_EXPORTED_KIND,
        "ExportAuditEvents",
        Some(tenant),
        Utc::now(),
    );
    exported.actor = Some(
        Actor::builder()
            .kind(ActorKind::Person)
            .person_id(person_id)
            .token_id(Some(token_id))
            .channel(ActorChannel::WebApi)
            .build(),
    );
    exported
}

async fn assert_exported_entry(
    fixture: &TestDatabase,
    tenant: Uuid,
    exported_id: Uuid,
    person_id: Uuid,
    token_id: Uuid,
) -> Result<()> {
    let entries = tenant_audit_entries(fixture.database.connection(), tenant, 10).await?;
    let saved: Vec<&AuditEntry> = entries
        .iter()
        .filter(|entry| entry.event_id == exported_id)
        .collect();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].actor_kind, Some(ActorKind::Person));
    assert_eq!(saved[0].actor_person_id, Some(person_id));
    assert_eq!(saved[0].actor_token_id, Some(token_id));
    assert_eq!(saved[0].actor_agent_id, None);
    Ok(())
}

fn attributed_task(tenant: Uuid, at: DateTime<Utc>) -> Event {
    let mut event = event("task.created", "CreateTask", Some(tenant), at);
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(Uuid::now_v7())
            .agent_id(Some(Uuid::now_v7()))
            .sign_in_id(Some(Uuid::now_v7()))
            .token_id(Some(Uuid::now_v7()))
            .channel(ActorChannel::Mcp)
            .build(),
    );
    let space = Uuid::now_v7();
    event.refs = Refs::builder()
        .record(Some(
            RecordRef::builder()
                .kind("task")
                .id(Uuid::now_v7())
                .key(Some("TSK-1".to_owned()))
                .token(Some("ABCDEF".to_owned()))
                .build(),
        ))
        .outermost(Some(RecordRef::builder().kind("space").id(space).build()))
        .space_id(Some(space))
        .build();
    event.metadata = [
        ("role".into(), json!("owner")),
        ("left".into(), json!(true)),
    ]
    .into_iter()
    .collect();
    event
}

fn entry_ids(entries: &[AuditEntry]) -> Vec<Uuid> {
    entries.iter().map(|entry| entry.event_id).collect()
}

async fn project(
    fixture: &TestDatabase,
    consumer: Arc<dyn ChangeConsumer>,
    events: &[Event],
    tenant: Uuid,
    expected: Uuid,
) -> Result<Vec<AuditEntry>> {
    let database = &fixture.database;
    register_positions(database, from_ref(&consumer)).await?;
    let wake = EventWake::default();
    append(database, wake.clone(), events).await?;
    let connection = database.connection();
    assert!(
        tenant_audit_entries(connection, tenant, 10)
            .await?
            .is_empty(),
        "the append commits independently of audit projection"
    );
    let runner = fixture.run(consumer, wake, Utc::now()).await?;
    let appeared = eventually(WAIT, async || {
        tenant_audit_entries(connection, tenant, 10)
            .await
            .is_ok_and(|entries| entries.iter().any(|entry| entry.event_id == expected))
    })
    .await;
    runner.stop().await;
    let entries = tenant_audit_entries(connection, tenant, 10).await?;
    assert!(
        appeared.is_ok(),
        "a committed event with audit enabled appears in the tenant's audit log"
    );
    Ok(entries)
}

struct TimedGate {
    tenant: Uuid,
    enabled_at: DateTime<Utc>,
    calls: Mutex<Vec<(Uuid, DateTime<Utc>)>>,
}

struct RejectingGate {
    rejected_at: DateTime<Utc>,
    plain_failure_at: DateTime<Utc>,
}

impl AuditGate for RejectingGate {
    fn records<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        _tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            if at == self.rejected_at {
                return Err(HandlerFailure {
                    code: "invalid_entitlement",
                    step: Some("lookup"),
                }
                .into());
            }
            if at == self.plain_failure_at {
                return Err(anyhow!("an entitlement lookup failed"));
            }
            Ok(true)
        })
    }
}

impl TimedGate {
    fn new(tenant: Uuid, enabled_at: DateTime<Utc>) -> Self {
        Self {
            tenant,
            enabled_at,
            calls: Mutex::default(),
        }
    }

    fn calls(&self) -> Result<Vec<(Uuid, DateTime<Utc>)>> {
        let mut calls = self
            .calls
            .lock()
            .map_err(|error| anyhow!("audit gate calls lock: {error}"))?
            .clone();
        calls.sort_unstable();
        Ok(calls)
    }
}

impl AuditGate for TimedGate {
    fn records<'a>(
        &'a self,
        _connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            self.calls
                .lock()
                .map_err(|error| anyhow!("audit gate calls lock: {error}"))?
                .push((tenant_id, at));
            Ok(tenant_id == self.tenant && at >= self.enabled_at)
        })
    }
}
