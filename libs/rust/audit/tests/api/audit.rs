use std::collections::BTreeMap;
use std::io;
use std::slice::from_ref;
use std::sync::{Arc, Mutex};

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use futures_util::future::BoxFuture;
use lorebay_audit::{AuditConsumer, AuditEntry, AuditGate, list_audit_entries};
use lorebay_core::{
    APPLY_FAILED, Actor, ActorChannel, ActorKind, Applied, ChangeConsumer, Event, EventLog,
    EventWake, HandlerFailure, LogHandler, Position, RecordRef, Refs, read_events,
    register_positions,
};
use lorebay_database::Database;
use lorebay_types::Parts;
use serde_json::json;
use uuid::Uuid;

use crate::helpers::{FixedGate, TestDatabase, WAIT, eventually, test_database};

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
        list_audit_entries(fixture.database.connection(), tenant_b, 10)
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
    let gate = Arc::new(TimedGate::new(tenant, enabled_at));
    let consumer = Arc::new(AuditConsumer::new(
        gate.clone(),
        BTreeMap::from([
            ("account.deleted".into(), vec![1]),
            ("extension.task.deleted".into(), vec![1]),
            ("task.created".into(), vec![1]),
        ]),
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
        "one entitlement decision covers every event at the same tenant and time"
    );
    assert_replay_and_limit(&fixture.database, consumer.as_ref(), tenant, expected).await
}

async fn append(database: &Database, wake: EventWake, events: &[Event]) -> Result<()> {
    let log = EventLog::new(Vec::new(), wake);
    Ok(database
        .write(async |transaction| log.append(transaction, events).await)
        .await?)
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
            entry.actor_token_id,
            &entry.actor_channel
        ),
        (
            &Some(ActorKind::Agent),
            Some(actor.person_id),
            actor.agent_id,
            actor.token_id,
            &Some(ActorChannel::Mcp)
        ),
        "the audit entry attributes an agent's call to its sponsor and token"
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
        entry_ids(&list_audit_entries(connection, tenant, u64::MAX).await?),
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
        entry_ids(&list_audit_entries(connection, tenant, u64::MAX).await?),
        expected,
        "reprocessing the same event leaves the timeline intact"
    );
    assert_eq!(
        entry_ids(&list_audit_entries(connection, tenant, 1).await?),
        expected[..1],
        "a bounded audit read keeps the newest entries first"
    );
    Ok(())
}

fn attributed_task(tenant: Uuid, at: DateTime<Utc>) -> Event {
    let mut event = event("task.created", "CreateTask", Some(tenant), at);
    event.actor = Some(
        Actor::builder()
            .kind(ActorKind::Agent)
            .person_id(Uuid::now_v7())
            .agent_id(Some(Uuid::now_v7()))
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

fn event(kind: &str, operation: &str, tenant: Option<Uuid>, at: DateTime<Utc>) -> Event {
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
        list_audit_entries(connection, tenant, 10).await?.is_empty(),
        "the append commits independently of audit projection"
    );
    let runner = fixture.run(consumer, wake, Utc::now()).await?;
    let appeared = eventually(WAIT, async || {
        list_audit_entries(connection, tenant, 10)
            .await
            .is_ok_and(|entries| entries.iter().any(|entry| entry.event_id == expected))
    })
    .await;
    runner.stop().await;
    let entries = list_audit_entries(connection, tenant, 10).await?;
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
    fn records(&self, tenant_id: Uuid, at: DateTime<Utc>) -> BoxFuture<'_, Result<bool>> {
        Box::pin(async move {
            self.calls
                .lock()
                .map_err(|error| anyhow!("audit gate calls lock: {error}"))?
                .push((tenant_id, at));
            Ok(tenant_id == self.tenant && at >= self.enabled_at)
        })
    }
}
