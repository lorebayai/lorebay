use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    APPLY_FAILED, ActorChannel, ActorKind, Applied, ChangeConsumer, Event, HandlerFailure,
    HandlerVersion, Hint, LiveBus, LogHandler, MOMENT_HOLD, OWNER_AUTHORIZED, RESYNC_KIND,
    RecordRef, Scope, Start, drain_in_steps, hold_moment_facts,
};
use lorebay_database::{Database, WriteError};
use lorebay_jobs::{JobContext, LeaseKey};
use lorebay_storage::{
    ErasureCause, Scope as ErasureScope, ScopeKind, StorageError, covering_tombstones,
};
use lorebay_types::Parts;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ColumnTrait, DatabaseExecutor, DatabaseTransaction, DbErr, EntityTrait, QueryFilter,
    QuerySelect, Set,
};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::entity::audit_event::{ActiveModel, Column, Entity};
use crate::export::AUDIT_LOG_EXPORTED_KIND;

pub const AUDIT_CONSUMER: &str = "audit";
/// Raised by hand whenever what the consumer writes changes.
pub const AUDIT_HANDLER_VERSION: i32 = 8;
pub const AUDIT_LEASE: LeaseKey = LeaseKey::new(4);

/// Answers whether the audit log records a tenant's events at a time. A Personal namespace answers false.
/// It reads rows only through `connection`, the write transaction or the read pool, and makes no outside call.
pub trait AuditGate: Send + Sync {
    fn records<'a>(
        &'a self,
        connection: &'a DatabaseExecutor<'a>,
        tenant_id: Uuid,
        at: DateTime<Utc>,
    ) -> BoxFuture<'a, Result<bool>>;
}

/// Records each eligible event once, starting at the head of the log; a `file.version_deleted` event is eligible only with `OWNER_AUTHORIZED` set to `true`.
pub struct AuditConsumer {
    bus: Option<Arc<dyn LiveBus>>,
    gate: Arc<dyn AuditGate>,
    kinds: BTreeMap<String, Vec<i16>>,
    pending_drain: AtomicBool,
}

impl AuditConsumer {
    /// `kinds` maps each event kind the audit log records to the schema versions it reads.
    pub fn new(gate: Arc<dyn AuditGate>, kinds: BTreeMap<String, Vec<i16>>) -> Self {
        Self {
            bus: None,
            gate,
            kinds,
            pending_drain: AtomicBool::new(false),
        }
    }

    /// Publishes live hints for new entries. All holders sharing a position must use the same bus configuration.
    pub fn with_bus(self, bus: Arc<dyn LiveBus>) -> Self {
        Self {
            bus: Some(bus),
            pending_drain: AtomicBool::new(false),
            ..self
        }
    }

    fn reads(&self, event: &Event) -> bool {
        self.kinds
            .get(&event.kind)
            .is_some_and(|versions| versions.contains(&event.schema_version))
    }

    async fn record(
        &self,
        transaction: &DatabaseTransaction,
        event: &Event,
        tenant_id: Uuid,
    ) -> Result<()> {
        let inserted = Entity::insert(audit_row(event, tenant_id))
            .on_conflict(OnConflict::column(Column::EventId).do_nothing().to_owned())
            .exec_without_returning(transaction)
            .await?;
        let expires_at = event
            .occurred_at
            .checked_add_signed(TimeDelta::from_std(MOMENT_HOLD)?)
            .context("the audit entry's expiry is outside the timestamp range")?;
        hold_moment_facts(transaction, event.id, expires_at).await?;
        if inserted > 0
            && let Some(bus) = &self.bus
        {
            bus.publish(transaction, &[audit_hint(tenant_id, AUDIT_CONSUMER)])
                .await?;
            self.pending_drain.store(true, Ordering::Release);
        }
        Ok(())
    }
}

impl Debug for AuditConsumer {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("AuditConsumer")
            .field("kinds", &self.kinds)
            .finish_non_exhaustive()
    }
}

impl ChangeConsumer for AuditConsumer {
    fn name(&self) -> &str {
        AUDIT_CONSUMER
    }

    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let connection = DatabaseExecutor::from(transaction);
            for event in events {
                let Some(tenant_id) = event.tenant_id else {
                    continue;
                };
                // The audit page refreshes immediately after the CSV download.
                let record_in_write = event.kind == AUDIT_LOG_EXPORTED_KIND
                    || event.kind == lorebay_core::COMMENT_REMOVED.name
                    || is_deletion(&event.kind)
                    || deleted_file_scope(event).is_some();
                if !record_in_write || !self.reads(event) || unrecorded_version_deletion(event) {
                    continue;
                }
                // Each deletion excepts its own scope, so its coverage is read on its own.
                if covered(transaction, event, &own_scopes(event, tenant_id)).await? {
                    continue;
                }
                if self
                    .gate
                    .records(&connection, tenant_id, event.occurred_at)
                    .await?
                {
                    self.record(transaction, event, tenant_id).await?;
                }
            }
            Ok(())
        })
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for AuditConsumer {
    fn handler_version(&self) -> HandlerVersion {
        HandlerVersion {
            library: AUDIT_HANDLER_VERSION,
            host: 0,
        }
    }

    fn lease_key(&self) -> LeaseKey {
        AUDIT_LEASE
    }

    fn start(&self) -> Start {
        Start::Head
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
            let connection = DatabaseExecutor::from(database.connection());
            let mut decisions = HashMap::new();
            let mut recorded = HashSet::new();
            for event in events {
                let Some(tenant_id) = event.tenant_id else {
                    continue;
                };
                // Every version deletion sits under its own version's tombstone; only an Owner-authorized one is recorded.
                if unrecorded_version_deletion(event) {
                    continue;
                }
                let records = match decisions.entry((tenant_id, event.occurred_at)) {
                    Entry::Occupied(entry) => *entry.get(),
                    Entry::Vacant(entry) => *entry.insert(
                        self.gate
                            .records(&connection, tenant_id, event.occurred_at)
                            .await?,
                    ),
                };
                if records {
                    recorded.insert(event.id);
                }
            }
            let mut parts = Parts::default();
            parts.insert(RecordedEvents(Arc::new(recorded)));
            Ok(parts)
        })
    }

    fn apply<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        event: &'a Event,
        read: &'a Parts,
        _after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            let Some(tenant_id) = event.tenant_id else {
                return Ok(Applied::Done);
            };
            let recorded = read.get::<RecordedEvents>().context(AUDIT_FAILURE)?;
            if !recorded.0.contains(&event.id) {
                return Ok(Applied::Done);
            }
            // `apply` takes one event at a time, and only a read inside the write sees a deletion committed after `read`.
            if covered(transaction, event, &[]).await? {
                return Ok(Applied::Done);
            }
            self.record(transaction, event, tenant_id).await?;
            Ok(Applied::Done)
        })
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let Some(bus) = &self.bus
                && self.pending_drain.swap(false, Ordering::AcqRel)
                && let Err(error) = bus.drain(database, Duration::ZERO).await
            {
                self.pending_drain.store(true, Ordering::Release);
                return Err(error);
            }
            Ok(())
        })
    }

    fn committed_in_job<'a>(
        &'a self,
        context: &'a JobContext,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            if let Some(bus) = &self.bus
                && self.pending_drain.swap(false, Ordering::AcqRel)
            {
                let cutoff = Utc::now();
                match drain_in_steps(&**bus, context, cutoff).await {
                    Ok(true) => return Ok(true),
                    Ok(false) => {
                        self.pending_drain.store(true, Ordering::Release);
                        return Ok(false);
                    }
                    Err(error) => {
                        self.pending_drain.store(true, Ordering::Release);
                        return Err(error);
                    }
                }
            }
            Ok(true)
        })
    }

    fn resync<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let Some(bus) = &self.bus else {
                return Ok(());
            };
            if publish_audit_resync(&**bus, database, events).await? {
                bus.drain(database, Duration::ZERO).await?;
            }
            Ok(())
        })
    }

    fn resync_in_job<'a>(
        &'a self,
        context: &'a JobContext,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let Some(bus) = &self.bus else {
                return Ok(true);
            };
            if !context
                .step(publish_audit_resync(&**bus, context.database(), events))
                .await?
            {
                return Ok(true);
            }
            let cutoff = Utc::now();
            drain_in_steps(&**bus, context, cutoff).await
        })
    }
}

async fn publish_audit_resync(
    bus: &dyn LiveBus,
    database: &Database,
    events: &[Event],
) -> Result<bool> {
    if events.is_empty() {
        return Ok(false);
    }
    database
        .write(async |tx| {
            let hints: Vec<_> = entry_tenants(tx, events)
                .await?
                .into_iter()
                .map(|tenant_id| audit_hint(tenant_id, RESYNC_KIND))
                .collect();
            if hints.is_empty() {
                return Ok(false);
            }
            bus.publish(tx, &hints)
                .await
                .map_err(ResyncFailure::Publish)?;
            Ok::<_, ResyncFailure>(true)
        })
        .await
        .map_err(|error| match error {
            WriteError::Database(error) => error.into(),
            WriteError::Operation(ResyncFailure::Publish(error)) => error,
            WriteError::Operation(ResyncFailure::Query(error)) => error.into(),
            WriteError::Timeout(error) => error.into(),
        })
}

const AUDIT_FAILURE: HandlerFailure = HandlerFailure {
    code: APPLY_FAILED,
    step: None,
};
const SPACE_DELETED: &str = "space.deleted";
const SPACE_RECORD: &str = "space";
const TENANT_DELETED: &str = "tenant.deleted";
const VERSION_DELETED: &str = "file.version_deleted";

#[derive(Debug, Error)]
enum ResyncFailure {
    // The write boundary would normalize a bus-supplied timeout before we can return the original error.
    #[error("{0}")]
    Publish(anyhow::Error),
    #[error(transparent)]
    Query(#[from] DbErr),
}

#[derive(Clone)]
struct RecordedEvents(Arc<HashSet<Uuid>>);

fn actor_channel(channel: &ActorChannel) -> String {
    match channel {
        ActorChannel::Cli => "cli",
        ActorChannel::Mcp => "mcp",
        ActorChannel::Web => "web",
        ActorChannel::WebApi => "web_api",
    }
    .into()
}

fn actor_kind(kind: &ActorKind) -> String {
    match kind {
        ActorKind::Agent => "agent",
        ActorKind::Person => "person",
    }
    .into()
}

fn audit_hint(tenant_id: Uuid, kind: &str) -> Hint {
    Hint {
        scope: Scope::Tenant { tenant_id },
        kinds: [kind.to_owned()].into(),
    }
}

fn audit_row(event: &Event, tenant_id: Uuid) -> ActiveModel {
    let actor = event.actor.as_ref();
    let target = target(event);
    let codes = event
        .metadata
        .iter()
        .filter(|(_, value)| value.is_string())
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    ActiveModel {
        event_id: Set(event.id),
        tenant_id: Set(tenant_id),
        kind: Set(event.kind.clone()),
        actor_kind: Set(actor.map(|actor| actor_kind(&actor.kind))),
        actor_person_id: Set(actor.map(|actor| actor.person_id)),
        actor_agent_id: Set(actor.and_then(|actor| actor.agent_id)),
        actor_sign_in_id: Set(actor.and_then(|actor| actor.sign_in_id)),
        actor_token_id: Set(actor.and_then(|actor| actor.token_id)),
        actor_channel: Set(actor.map(|actor| actor_channel(&actor.channel))),
        target_kind: Set(target.map(|target| target.kind.clone())),
        target_id: Set(target.map(|target| target.id)),
        target_key: Set(target.and_then(|target| target.key.clone())),
        target_token: Set(target.and_then(|target| target.token.clone())),
        space_id: Set(event.refs.space_id),
        codes: Set(Value::Object(codes)),
        is_deletion: Set(is_deletion(&event.kind)),
        occurred_at: Set(event.occurred_at.fixed_offset()),
        created_at: Set(Utc::now().fixed_offset()),
    }
}

async fn covered(
    transaction: &DatabaseTransaction,
    event: &Event,
    except: &[ErasureScope],
) -> Result<bool, DbErr> {
    let scopes: Vec<_> = event_scopes(event)
        .filter(|scope| !except.contains(scope))
        .collect();
    let tombstones = covering_tombstones(transaction, &scopes)
        .await
        .map_err(read_failure)?;
    // Removed and erased content keeps its entries; only a deletion stops one.
    Ok(tombstones
        .iter()
        .any(|tombstone| tombstone.cause == ErasureCause::Deletion))
}

async fn entry_tenants(
    transaction: &DatabaseTransaction,
    events: &[Event],
) -> Result<BTreeSet<Uuid>, DbErr> {
    let mut tenants = BTreeSet::new();
    for batch in events.chunks(QUERY_PART) {
        let ids: BTreeSet<_> = batch.iter().map(|event| event.id).collect();
        tenants.extend(
            Entity::find()
                .select_only()
                .column(Column::TenantId)
                .filter(Column::EventId.is_in(ids))
                .distinct()
                .into_tuple::<Uuid>()
                .all(transaction)
                .await?,
        );
    }
    Ok(tenants)
}

fn event_scopes(event: &Event) -> impl Iterator<Item = ErasureScope> {
    let records = [&event.refs.record, &event.refs.outermost]
        .into_iter()
        .flatten()
        .map(|record| record.id);
    [
        event.tenant_id.map(|id| (ScopeKind::Tenant, id)),
        event.account_id.map(|id| (ScopeKind::Account, id)),
        event.refs.space_id.map(|id| (ScopeKind::Space, id)),
    ]
    .into_iter()
    .flatten()
    .chain(records.flat_map(record_scopes))
    .map(|(kind, id)| ErasureScope { kind, id })
}

fn is_deletion(kind: &str) -> bool {
    kind.rsplit_once('.')
        .is_some_and(|(_, action)| action == "deleted")
}

// A deletion excepts only the scope it deletes, so one naming no target stays under a deleted tenant or space.
fn own_scopes(event: &Event, tenant_id: Uuid) -> Vec<ErasureScope> {
    let own = match event.kind.as_str() {
        TENANT_DELETED => vec![(ScopeKind::Tenant, tenant_id)],
        SPACE_DELETED => space_scopes(event),
        VERSION_DELETED => deleted_file_scope(event)
            .map(|id| (ScopeKind::Version, id))
            .into_iter()
            .collect(),
        _ => target(event).map_or_else(Vec::new, |target| record_scopes(target.id).into()),
    };
    own.into_iter()
        .map(|(kind, id)| ErasureScope { kind, id })
        .collect()
}

fn deleted_file_scope(event: &Event) -> Option<Uuid> {
    if event.kind != VERSION_DELETED || event.operation != "DeleteFile" {
        return None;
    }
    event.metadata.get("version_id")?.as_str()?.parse().ok()
}

fn read_failure(error: StorageError) -> DbErr {
    match error {
        // The write's retry loop classifies the database error, so keep it intact.
        StorageError::Other(source) => source
            .downcast::<DbErr>()
            .unwrap_or_else(|source| DbErr::Custom(format!("{source:#}"))),
        other => DbErr::Custom(other.to_string()),
    }
}

// A record ref names a file or another record, and no ID repeats across kinds.
fn record_scopes(id: Uuid) -> [(ScopeKind, Uuid); 2] {
    [(ScopeKind::Record, id), (ScopeKind::File, id)]
}

fn space_scopes(event: &Event) -> Vec<(ScopeKind, Uuid)> {
    let Some(space_id) = event.refs.space_id else {
        return Vec::new();
    };
    let mut scopes = vec![(ScopeKind::Space, space_id)];
    if event
        .refs
        .record
        .as_ref()
        .is_some_and(|record| record.kind == SPACE_RECORD && record.id == space_id)
    {
        scopes.extend(record_scopes(space_id));
    }
    scopes
}

fn target(event: &Event) -> Option<&RecordRef> {
    event.refs.record.as_ref().or(event.refs.outermost.as_ref())
}

fn unrecorded_version_deletion(event: &Event) -> bool {
    event.kind == VERSION_DELETED
        && event.metadata.get(OWNER_AUTHORIZED) != Some(&Value::Bool(true))
}

// Bounds query bind parameters independently of the event read batch.
const QUERY_PART: usize = 100;
