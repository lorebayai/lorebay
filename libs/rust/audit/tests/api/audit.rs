use std::collections::{BTreeMap, HashMap};
use std::io;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Timelike, Utc};
use lorebay_audit::{AuditConsumer, AuditEntry, AuditRetention, retention_rules};
use lorebay_core::{
    Actor, ActorChannel, ActorKind, ChangeConsumer, Event, EventLog, EventWake, FactName,
    RecordRef, Refs, keep_moment_facts, register_positions,
};
use lorebay_jobs::{JobRunner, jobs};
use lorebay_storage::{Scope as StorageScope, ScopeKind};
use lorebay_types::SystemClock;
use serde_json::json;
use uuid::Uuid;

use crate::helpers::{
    FixedGate, TestDatabase, WAIT, append, audit_facts_through_retention, event, eventually,
    harbor_names, tenant_audit_entries, test_database,
};

#[tokio::test]
async fn audit_entry_holds_moment_facts() -> Result<()> {
    // The default `history.audit_log`, then a raised and a lowered one.
    for days in [400, 800, 100] {
        audit_entry_keeps_names(Duration::from_secs(days * 86_400)).await?;
    }
    Ok(())
}

async fn audit_entry_keeps_names(audit_kept: Duration) -> Result<()> {
    let mut fixture = test_database().await?;
    fixture.audit_kept = audit_kept;
    let database = &fixture.database;
    let tenant = Uuid::now_v7();
    let at = DateTime::from_timestamp(1_800_000_000, 0).context("a valid time")?;
    let consumer: Arc<dyn ChangeConsumer> = Arc::new(AuditConsumer::new(
        Arc::new(FixedGate([tenant].into())),
        BTreeMap::from([("task.created".into(), vec![1])]),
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
        "an audit entry kept {audit_kept:?} keeps its moment's names that long"
    );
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
async fn audit_retention_deletes_entries_past_occurrence_window() -> Result<()> {
    let fixture = test_database().await?;
    let tenant = Uuid::now_v7();
    let consumer = Arc::new(AuditConsumer::new(
        Arc::new(FixedGate([tenant].into())),
        BTreeMap::from([("task.created".into(), vec![1])]),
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
