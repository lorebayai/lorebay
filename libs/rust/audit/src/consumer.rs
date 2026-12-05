use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_core::{
    APPLY_FAILED, ActorChannel, ActorKind, Applied, BATCH_SIZE, ChangeConsumer, Event,
    HandlerFailure, HandlerVersion, Hint, LiveBus, LogHandler, RESYNC_KIND, Scope, Start,
};
use lorebay_database::{Database, WriteError};
use lorebay_jobs::LeaseKey;
use lorebay_types::Parts;
use sea_orm::sea_query::OnConflict;
use sea_orm::{
    ColumnTrait, DatabaseTransaction, DbErr, EntityTrait, QueryFilter, QuerySelect, Set,
};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::entity::audit_event::{ActiveModel, Column, Entity};

pub const AUDIT_CONSUMER: &str = "audit";
/// Raised by hand whenever what the consumer writes changes.
pub const AUDIT_HANDLER_VERSION: i32 = 2;
pub const AUDIT_LEASE: LeaseKey = LeaseKey::new(4);

/// Answers whether the audit log records a tenant's events at a time. A Personal namespace answers false.
pub trait AuditGate: Send + Sync {
    fn records<'a>(&'a self, tenant_id: Uuid, at: DateTime<Utc>) -> BoxFuture<'a, Result<bool>>;
}

// TODO(#354): build from Entitlements and the server key audit, and register it.
/// Records each eligible event once, starting at the head of the log.
pub struct AuditConsumer {
    bus: Option<Arc<dyn LiveBus>>,
    gate: Arc<dyn AuditGate>,
    kinds: BTreeMap<String, Vec<i16>>,
}

impl AuditConsumer {
    /// `kinds` maps each event kind the audit log records to the schema versions it reads.
    pub fn new(gate: Arc<dyn AuditGate>, kinds: BTreeMap<String, Vec<i16>>) -> Self {
        Self {
            bus: None,
            gate,
            kinds,
        }
    }

    // TODO(#355): pass the server's live bus.
    /// Publishes live hints for new entries. All holders sharing a position must use the same bus configuration.
    pub fn with_bus(self, bus: Arc<dyn LiveBus>) -> Self {
        Self {
            bus: Some(bus),
            ..self
        }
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
        _database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        Box::pin(async move {
            let mut decisions = HashMap::new();
            let mut recorded = HashSet::new();
            for event in events {
                let Some(tenant_id) = event.tenant_id else {
                    continue;
                };
                let records = match decisions.entry((tenant_id, event.occurred_at)) {
                    Entry::Occupied(entry) => *entry.get(),
                    Entry::Vacant(entry) => {
                        *entry.insert(self.gate.records(tenant_id, event.occurred_at).await?)
                    }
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
            let inserted = Entity::insert(audit_row(event, tenant_id))
                .on_conflict(OnConflict::column(Column::EventId).do_nothing().to_owned())
                .exec_without_returning(transaction)
                .await?;
            if inserted > 0
                && let Some(bus) = &self.bus
            {
                bus.publish(transaction, &[audit_hint(tenant_id, AUDIT_CONSUMER)])
                    .await?;
            }
            Ok(Applied::Done)
        })
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            if let Some(bus) = &self.bus {
                bus.drain(database, Duration::ZERO).await?;
            }
            Ok(())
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
            if events.is_empty() {
                return Ok(());
            }
            let queued = database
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
                })?;
            if queued {
                bus.drain(database, Duration::ZERO).await?;
            }
            Ok(())
        })
    }
}

const AUDIT_FAILURE: HandlerFailure = HandlerFailure {
    code: APPLY_FAILED,
    step: None,
};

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
    let target = event.refs.record.as_ref().or(event.refs.outermost.as_ref());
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
        actor_token_id: Set(actor.and_then(|actor| actor.token_id)),
        actor_channel: Set(actor.map(|actor| actor_channel(&actor.channel))),
        target_kind: Set(target.map(|target| target.kind.clone())),
        target_id: Set(target.map(|target| target.id)),
        target_key: Set(target.and_then(|target| target.key.clone())),
        target_token: Set(target.and_then(|target| target.token.clone())),
        space_id: Set(event.refs.space_id),
        codes: Set(Value::Object(codes)),
        is_deletion: Set(event
            .kind
            .rsplit_once('.')
            .is_some_and(|(_, action)| action == "deleted")),
        occurred_at: Set(event.occurred_at.fixed_offset()),
        created_at: Set(Utc::now().fixed_offset()),
    }
}

async fn entry_tenants(
    transaction: &DatabaseTransaction,
    events: &[Event],
) -> Result<BTreeSet<Uuid>, DbErr> {
    let mut tenants = BTreeSet::new();
    for batch in events.chunks(BATCH_SIZE as usize) {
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
