use std::collections::{BTreeMap, HashMap};
use std::io;
use std::slice::from_ref;
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use lorebay_audit::{AUDIT_CONSUMER, AuditConsumer, AuditEntry, AuditGate};
use lorebay_core::{
    ChangeConsumer, Event, EventLog, EventWake, FactName, Hint, OWNER_AUTHORIZED, RecordRef,
    Scope as LiveScope, keep_moment_facts, register_positions,
};
use lorebay_storage::{
    Erasure, ErasureCause, ErasureParts, ErasureRegistry, PurgeClass, Scope, ScopeKind, erase,
    purge_functions,
};
use serde_json::json;
use uuid::Uuid;

use crate::helpers::{
    FixedGate, TestDatabase, WAIT, append, audit_facts_through_retention, event, eventually,
    harbor_names, tenant_audit_entries, test_database,
};
use crate::recording_bus::RecordingBus;
use crate::stored_gate::StoredGate;

const COMMENT_DELETED: &str = "comment.deleted";
const EXTENSION_TASK_DELETED: &str = "extension.task.deleted";
const FILE_DELETED: &str = "file.deleted";
const SPACE_DELETED: &str = "space.deleted";
const TASK_CREATED: &str = "task.created";
const TASK_REMOVED: &str = "task.removed";
const TENANT_DELETED: &str = "tenant.deleted";
const VERSION_DELETED: &str = "file.version_deleted";

#[tokio::test]
async fn audit_writes_no_entry_when_space_is_deleted() -> Result<()> {
    let tenant = Uuid::now_v7();
    let scenario = Scenario::new(&[tenant]).await?;
    let space = Uuid::now_v7();
    scenario
        .tombstone(&erasure(
            ScopeKind::Space,
            space,
            tenant,
            ErasureCause::Deletion,
        ))
        .await?;
    let deleted = in_space(task(TASK_CREATED, "CreateTask", tenant), space);
    let kept = in_space(task(TASK_CREATED, "CreateTask", tenant), Uuid::now_v7());
    scenario.append_and_run(from_ref(&deleted), &kept).await?;

    assert_eq!(
        entry_ids(&scenario.entries(tenant).await?),
        [kept.id],
        "a deleted space's changes keep no audit entry"
    );
    Ok(())
}

#[tokio::test]
async fn audit_keeps_entry_when_record_is_removed() -> Result<()> {
    let tenant = Uuid::now_v7();
    let scenario = Scenario::new(&[tenant]).await?;
    let removed = in_space(task(TASK_REMOVED, "RemoveTask", tenant), Uuid::now_v7());
    let record = removed
        .refs
        .record
        .as_ref()
        .context("a task event names its record")?;
    scenario
        .tombstone(&erasure(
            ScopeKind::Record,
            record.id,
            tenant,
            ErasureCause::Removal,
        ))
        .await?;
    scenario.append_and_run(&[], &removed).await?;

    assert_eq!(
        entry_ids(&scenario.entries(tenant).await?),
        [removed.id],
        "removed content keeps its audit entry"
    );
    Ok(())
}

#[tokio::test]
async fn tenant_deletion_records_entry_in_own_write() -> Result<()> {
    let (tenant, witness_tenant) = (Uuid::now_v7(), Uuid::now_v7());
    let scenario = Scenario::new(&[tenant, witness_tenant]).await?;
    let deleted = tenant_deleted(tenant);
    scenario
        .erase_and_append(
            &[erasure(
                ScopeKind::Tenant,
                tenant,
                tenant,
                ErasureCause::Deletion,
            )],
            from_ref(&deleted),
        )
        .await?;

    assert_eq!(
        deletion_entries(&scenario.entries(tenant).await?),
        [(deleted.id, true)],
        "a tenant's deletion records its entry in the deleting write"
    );
    assert_eq!(
        scenario
            .recording
            .pending(&scenario.fixture.database)
            .await?,
        [tenant_hint(tenant)],
        "the deleting write queues the tenant's hint for the next drain"
    );

    let witness = task(TASK_CREATED, "CreateTask", witness_tenant);
    scenario.append_and_run(&[], &witness).await?;
    assert_eq!(
        deletion_entries(&scenario.entries(tenant).await?),
        [(deleted.id, true)],
        "the audit job writes no second entry for a deletion its write recorded"
    );
    assert_eq!(
        scenario.hints(tenant).await?,
        1,
        "the deletion's entry hints its tenant once"
    );
    Ok(())
}

#[tokio::test]
async fn tenant_deletion_holds_moment_facts_in_own_write() -> Result<()> {
    let (tenant, witness_tenant) = (Uuid::now_v7(), Uuid::now_v7());
    let scenario = Scenario::new(&[tenant, witness_tenant]).await?;
    let mut deleted = tenant_deleted(tenant);
    deleted.occurred_at = DateTime::from_timestamp(1_800_000_000, 0).context("a valid time")?;
    let names = harbor_names();
    let kept_names: BTreeMap<_, _> = names
        .iter()
        .map(|(id, name)| {
            (
                *id,
                FactName {
                    name: name.clone(),
                    scopes: vec![Scope {
                        kind: ScopeKind::Record,
                        id: *id,
                    }],
                },
            )
        })
        .collect();
    let erasures = [erasure(
        ScopeKind::Tenant,
        tenant,
        tenant,
        ErasureCause::Deletion,
    )];
    let registry = ErasureRegistry::new(purge_functions(), Vec::new())?;
    let log = EventLog::new(vec![scenario.consumer.clone()], scenario.wake.clone());
    scenario
        .fixture
        .database
        .write(async |tx| {
            erase(tx, &registry, &erasures, &ErasureParts::new())
                .await
                .map_err(io::Error::other)?;
            keep_moment_facts(tx, &deleted, &kept_names)
                .await
                .map_err(io::Error::other)?;
            log.append(tx, from_ref(&deleted))
                .await
                .map_err(io::Error::other)
        })
        .await?;

    let consumer: Arc<dyn ChangeConsumer> = scenario.consumer.clone();
    let wake = scenario.wake.clone();
    assert_eq!(
        audit_facts_through_retention(&scenario.fixture, consumer, wake, &deleted, witness_tenant)
            .await?,
        HashMap::from([(deleted.id, names)]),
        "a deletion's in-write entry keeps its moment's names after event retention deletes the event"
    );
    Ok(())
}

#[tokio::test]
async fn space_record_and_file_deletions_record_entries_in_own_write() -> Result<()> {
    let tenant = Uuid::now_v7();
    let scenario = Scenario::new(&[tenant]).await?;
    let (space, kept_space) = (Uuid::now_v7(), Uuid::now_v7());
    let (comment, comment_deleted) = deleted_record(
        (COMMENT_DELETED, "DeleteComment"),
        "comment",
        tenant,
        kept_space,
    );
    let (_, mut file_deleted) =
        deleted_record((FILE_DELETED, "DeleteFile"), "file", tenant, kept_space);
    let version = Uuid::now_v7();
    file_deleted.refs.version = Some(1);
    file_deleted
        .metadata
        .insert("version_id".into(), json!(version));
    let erasures = [
        (ScopeKind::Space, space),
        (ScopeKind::Record, comment),
        (ScopeKind::Version, version),
    ]
    .map(|(kind, id)| erasure(kind, id, tenant, ErasureCause::Deletion));
    let deletions = [space_deleted(tenant, space), comment_deleted, file_deleted];
    scenario.erase_and_append(&erasures, &deletions).await?;

    let mut recorded = deletion_entries(&scenario.entries(tenant).await?);
    recorded.sort_unstable();
    let mut expected: Vec<_> = deletions.iter().map(|event| (event.id, true)).collect();
    expected.sort_unstable();
    assert_eq!(
        recorded, expected,
        "a space's, record's and file's deletions each record their entry in the deleting write"
    );
    Ok(())
}

#[tokio::test]
async fn outermost_deletion_records_entry_in_own_write() -> Result<()> {
    let tenant = Uuid::now_v7();
    let scenario = Scenario::new(&[tenant]).await?;
    let outermost = RecordRef::builder().kind("task").id(Uuid::now_v7()).build();
    let mut deleted = in_space(
        event(
            EXTENSION_TASK_DELETED,
            "DeleteTask",
            Some(tenant),
            Utc::now(),
        ),
        Uuid::now_v7(),
    );
    deleted.refs.outermost = Some(outermost.clone());
    scenario
        .erase_and_append(
            &[erasure(
                ScopeKind::Record,
                outermost.id,
                tenant,
                ErasureCause::Deletion,
            )],
            from_ref(&deleted),
        )
        .await?;

    let targets: Vec<_> = scenario
        .entries(tenant)
        .await?
        .into_iter()
        .map(|entry| (entry.event_id, entry.target_kind, entry.target_id))
        .collect();
    assert_eq!(
        targets,
        [(deleted.id, Some(outermost.kind), Some(outermost.id))],
        "a deletion naming only its outermost record records its entry, about that record, in the deleting write"
    );
    Ok(())
}

#[tokio::test]
async fn deletion_records_entry_in_own_write_when_gate_reads_rows() -> Result<()> {
    let tenant = Uuid::now_v7();
    let fixture = test_database().await?;
    let gate = StoredGate::new(&fixture.database, &[tenant]).await?;
    let scenario = Scenario::with_gate(fixture, Arc::new(gate)).await?;
    let (comment, deleted) = deleted_record(
        (COMMENT_DELETED, "DeleteComment"),
        "comment",
        tenant,
        Uuid::now_v7(),
    );
    scenario
        .erase_and_append(
            &[erasure(
                ScopeKind::Record,
                comment,
                tenant,
                ErasureCause::Deletion,
            )],
            from_ref(&deleted),
        )
        .await?;

    assert_eq!(
        deletion_entries(&scenario.entries(tenant).await?),
        [(deleted.id, true)],
        "a gate reading its rows through the deleting write's transaction lets the deletion record its entry"
    );
    let witness = in_space(task(TASK_CREATED, "CreateTask", tenant), Uuid::now_v7());
    scenario.append_and_run(&[], &witness).await?;
    let mut recorded = entry_ids(&scenario.entries(tenant).await?);
    recorded.sort_unstable();
    let mut expected = vec![deleted.id, witness.id];
    expected.sort_unstable();
    assert_eq!(
        recorded, expected,
        "the audit job's gate reads its rows through the pool"
    );
    Ok(())
}

#[tokio::test]
async fn deletions_record_no_entry_when_tenant_is_deleted() -> Result<()> {
    let (tenant, witness_tenant) = (Uuid::now_v7(), Uuid::now_v7());
    let scenario = Scenario::new(&[tenant, witness_tenant]).await?;
    scenario
        .tombstone(&erasure(
            ScopeKind::Tenant,
            tenant,
            tenant,
            ErasureCause::Deletion,
        ))
        .await?;
    let space = Uuid::now_v7();
    let unscoped = event(COMMENT_DELETED, "DeleteComment", Some(tenant), Utc::now());
    scenario
        .erase_and_append(
            &[erasure(
                ScopeKind::Space,
                space,
                tenant,
                ErasureCause::Deletion,
            )],
            &[space_deleted(tenant, space), unscoped],
        )
        .await?;

    assert!(
        scenario.entries(tenant).await?.is_empty()
            && scenario
                .recording
                .pending(&scenario.fixture.database)
                .await?
                .is_empty(),
        "a deleted tenant's deletions, of a space or naming no target, record no entry and queue no hint in their write"
    );
    let witness = task(TASK_CREATED, "CreateTask", witness_tenant);
    scenario.append_and_run(&[], &witness).await?;
    assert!(
        scenario.entries(tenant).await?.is_empty(),
        "the audit job records nothing under a deleted tenant"
    );
    Ok(())
}

#[tokio::test]
async fn version_deletion_records_entry_when_owner_authorized() -> Result<()> {
    let tenant = Uuid::now_v7();
    let scenario = Scenario::new(&[tenant]).await?;
    let space = Uuid::now_v7();
    let deleted = version_deleted(tenant, space, Some(true));
    let mut file_deleted = version_deleted(tenant, space, Some(true));
    file_deleted.operation = "DeleteFile".into();
    let own_version = Uuid::now_v7();
    file_deleted
        .metadata
        .insert("version_id".into(), json!(own_version));
    let mut covered = file_deleted.clone();
    covered.id = Uuid::now_v7();
    let task = Uuid::now_v7();
    covered.refs.outermost = Some(RecordRef::builder().kind("task").id(task).build());
    let mut file_covered = file_deleted.clone();
    file_covered.id = Uuid::now_v7();
    let file = Uuid::now_v7();
    file_covered.refs.record.as_mut().unwrap().id = file;
    let erasures = [
        (ScopeKind::Version, Uuid::now_v7()),
        (ScopeKind::Version, own_version),
        (ScopeKind::File, file),
        (ScopeKind::Record, task),
    ]
    .map(|(kind, id)| erasure(kind, id, tenant, ErasureCause::Deletion));
    scenario
        .erase_and_append(
            &erasures,
            &[file_deleted.clone(), covered, file_covered, deleted.clone()],
        )
        .await?;
    assert_eq!(
        entry_ids(&scenario.entries(tenant).await?),
        [file_deleted.id],
        "only the Owner's version deletion in a live task records its entry in the write"
    );
    scenario.run_until_recorded(&deleted).await?;

    let mut recorded = entry_ids(&scenario.entries(tenant).await?);
    recorded.sort_unstable();
    let mut expected = [file_deleted.id, deleted.id];
    expected.sort_unstable();
    assert_eq!(
        recorded, expected,
        "the audit job keeps both Owner entries without duplicating the version deletion"
    );
    Ok(())
}

#[tokio::test]
async fn version_deletion_records_no_entry_when_owner_fact_missing() -> Result<()> {
    let tenant = Uuid::now_v7();
    let scenario = Scenario::new(&[tenant]).await?;
    let (space, version) = (Uuid::now_v7(), Uuid::now_v7());
    let deletions = [
        version_deleted(tenant, space, None),
        version_deleted(tenant, space, Some(false)),
    ];
    scenario
        .erase_and_append(
            &[erasure(
                ScopeKind::Version,
                version,
                tenant,
                ErasureCause::Deletion,
            )],
            &deletions,
        )
        .await?;
    let witness = in_space(task(TASK_CREATED, "CreateTask", tenant), Uuid::now_v7());
    scenario.append_and_run(&[], &witness).await?;

    assert_eq!(
        entry_ids(&scenario.entries(tenant).await?),
        [witness.id],
        "a version deletion Core did not authorize as the Owner's keeps no entry"
    );
    Ok(())
}

#[tokio::test]
async fn version_deletion_records_no_entry_when_space_is_deleted() -> Result<()> {
    let tenant = Uuid::now_v7();
    let scenario = Scenario::new(&[tenant]).await?;
    let (space, version) = (Uuid::now_v7(), Uuid::now_v7());
    let deleted = version_deleted(tenant, space, Some(true));
    scenario
        .erase_and_append(
            &[erasure(
                ScopeKind::Version,
                version,
                tenant,
                ErasureCause::Deletion,
            )],
            from_ref(&deleted),
        )
        .await?;
    scenario
        .tombstone(&erasure(
            ScopeKind::Space,
            space,
            tenant,
            ErasureCause::Deletion,
        ))
        .await?;
    let witness = in_space(task(TASK_CREATED, "CreateTask", tenant), Uuid::now_v7());
    scenario.append_and_run(&[], &witness).await?;

    assert_eq!(
        entry_ids(&scenario.entries(tenant).await?),
        [witness.id],
        "a deleted space keeps no entry for an Owner's version deletion"
    );
    Ok(())
}

struct Scenario {
    consumer: Arc<AuditConsumer>,
    fixture: TestDatabase,
    recording: Arc<RecordingBus>,
    wake: EventWake,
}

impl Scenario {
    async fn new(tenants: &[Uuid]) -> Result<Self> {
        let fixture = test_database().await?;
        let gate = FixedGate(tenants.iter().copied().collect());
        Self::with_gate(fixture, Arc::new(gate)).await
    }

    async fn with_gate(fixture: TestDatabase, gate: Arc<dyn AuditGate>) -> Result<Self> {
        let recording = Arc::new(RecordingBus::new(&fixture.database).await?);
        let kinds = [
            COMMENT_DELETED,
            EXTENSION_TASK_DELETED,
            FILE_DELETED,
            SPACE_DELETED,
            TASK_CREATED,
            TASK_REMOVED,
            TENANT_DELETED,
            VERSION_DELETED,
        ]
        .into_iter()
        .map(|kind| (kind.to_owned(), vec![1]))
        .collect::<BTreeMap<_, _>>();
        let consumer = Arc::new(AuditConsumer::new(gate, kinds).with_bus(recording.clone()));
        let registered: Arc<dyn ChangeConsumer> = consumer.clone();
        register_positions(&fixture.database, from_ref(&registered)).await?;
        Ok(Self {
            consumer,
            fixture,
            recording,
            wake: EventWake::default(),
        })
    }

    async fn tombstone(&self, erasure: &Erasure) -> Result<()> {
        self.erase_and_append(from_ref(erasure), &[]).await
    }

    async fn erase_and_append(&self, erasures: &[Erasure], events: &[Event]) -> Result<()> {
        let registry = ErasureRegistry::new(purge_functions(), Vec::new())?;
        let log = EventLog::new(vec![self.consumer.clone()], self.wake.clone());
        self.fixture
            .database
            .write(async |tx| {
                erase(tx, &registry, erasures, &ErasureParts::new())
                    .await
                    .map_err(io::Error::other)?;
                log.append(tx, events).await.map_err(io::Error::other)
            })
            .await?;
        Ok(())
    }

    async fn append_and_run(&self, events: &[Event], witness: &Event) -> Result<()> {
        let appended: Vec<_> = events.iter().chain([witness]).cloned().collect();
        append(&self.fixture.database, self.wake.clone(), &appended).await?;
        self.run_until_recorded(witness).await
    }

    async fn run_until_recorded(&self, witness: &Event) -> Result<()> {
        let tenant = witness.tenant_id.context("a witness names its tenant")?;
        let consumer: Arc<dyn ChangeConsumer> = self.consumer.clone();
        let runner = self
            .fixture
            .run(consumer, self.wake.clone(), Utc::now())
            .await?;
        let reached = eventually(WAIT, async || {
            self.entries(tenant)
                .await
                .is_ok_and(|entries| entry_ids(&entries).contains(&witness.id))
        })
        .await;
        runner.stop().await;
        reached.context("the audit job reaches the event appended last")?;
        Ok(())
    }

    async fn entries(&self, tenant: Uuid) -> Result<Vec<AuditEntry>> {
        tenant_audit_entries(self.fixture.database.connection(), tenant, u64::MAX).await
    }

    async fn hints(&self, tenant: Uuid) -> Result<usize> {
        let pending = self.recording.pending(&self.fixture.database).await?;
        let delivered = self.recording.delivered()?.into_iter().flatten();
        Ok(pending
            .into_iter()
            .chain(delivered)
            .filter(|hint| *hint == tenant_hint(tenant))
            .count())
    }
}

fn deleted_record(
    (kind, operation): (&str, &str),
    record_kind: &str,
    tenant: Uuid,
    space: Uuid,
) -> (Uuid, Event) {
    let id = Uuid::now_v7();
    let mut deleted = in_space(event(kind, operation, Some(tenant), Utc::now()), space);
    deleted.refs.record = Some(RecordRef::builder().kind(record_kind).id(id).build());
    (id, deleted)
}

fn deletion_entries(entries: &[AuditEntry]) -> Vec<(Uuid, bool)> {
    entries
        .iter()
        .map(|entry| (entry.event_id, entry.is_deletion))
        .collect()
}

fn entry_ids(entries: &[AuditEntry]) -> Vec<Uuid> {
    entries.iter().map(|entry| entry.event_id).collect()
}

fn erasure(kind: ScopeKind, id: Uuid, tenant: Uuid, cause: ErasureCause) -> Erasure {
    Erasure::builder()
        .scope(Scope::builder().kind(kind).id(id).build())
        .tenant_id(Some(tenant))
        .space_id(None::<Uuid>)
        .cause(cause)
        .class(PurgeClass::Day)
        .build()
}

fn in_space(mut event: Event, space: Uuid) -> Event {
    event.refs.space_id = Some(space);
    event
}

fn space_deleted(tenant: Uuid, space: Uuid) -> Event {
    let mut deleted = in_space(
        event(SPACE_DELETED, "DeleteSpace", Some(tenant), Utc::now()),
        space,
    );
    deleted.refs.record = Some(RecordRef::builder().kind("space").id(space).build());
    deleted
}

fn task(kind: &str, operation: &str, tenant: Uuid) -> Event {
    let mut event = event(kind, operation, Some(tenant), Utc::now());
    event.refs.record = Some(RecordRef::builder().kind("task").id(Uuid::now_v7()).build());
    event
}

fn tenant_hint(tenant_id: Uuid) -> Hint {
    Hint {
        scope: LiveScope::Tenant { tenant_id },
        kinds: [AUDIT_CONSUMER.to_owned()].into(),
    }
}

fn tenant_deleted(tenant: Uuid) -> Event {
    let mut deleted = event(TENANT_DELETED, "DeleteTenant", Some(tenant), Utc::now());
    deleted.refs.record = Some(RecordRef::builder().kind("tenant").id(tenant).build());
    deleted
}

fn version_deleted(tenant: Uuid, space: Uuid, owner_authorized: Option<bool>) -> Event {
    let mut event = in_space(
        event(VERSION_DELETED, "DeleteVersion", Some(tenant), Utc::now()),
        space,
    );
    event.refs.record = Some(RecordRef::builder().kind("file").id(Uuid::now_v7()).build());
    event.refs.version = Some(2);
    if let Some(authorized) = owner_authorized {
        event
            .metadata
            .insert(OWNER_AUTHORIZED.into(), json!(authorized));
    }
    event
}
