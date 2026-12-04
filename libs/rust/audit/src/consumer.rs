use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    APPLY_FAILED, ActorChannel, ActorKind, Applied, ChangeConsumer, Event, HandlerFailure,
    HandlerVersion, LogHandler, Start,
};
use lorebay_database::Database;
use lorebay_jobs::LeaseKey;
use lorebay_types::Parts;
use sea_orm::sea_query::OnConflict;
use sea_orm::{DatabaseTransaction, EntityTrait, Set};
use serde_json::Value;
use uuid::Uuid;

use crate::entity::audit_event::{ActiveModel, Column, Entity};

pub const AUDIT_CONSUMER: &str = "audit";
/// Raised by hand whenever what the consumer writes changes.
pub const AUDIT_HANDLER_VERSION: i32 = 1;
pub const AUDIT_LEASE: LeaseKey = LeaseKey::new(4);

/// Answers whether the audit log records a tenant's events at a time. A Personal namespace answers false.
pub trait AuditGate: Send + Sync {
    fn records<'a>(&'a self, tenant_id: Uuid, at: DateTime<Utc>) -> BoxFuture<'a, Result<bool>>;
}

// TODO(#354): build from Entitlements and the server key audit, and register it.
/// Records each eligible event once, starting at the head of the log.
pub struct AuditConsumer {
    gate: Arc<dyn AuditGate>,
    kinds: BTreeMap<String, Vec<i16>>,
}

impl AuditConsumer {
    /// `kinds` maps each event kind the audit log records to the schema versions it reads.
    pub fn new(gate: Arc<dyn AuditGate>, kinds: BTreeMap<String, Vec<i16>>) -> Self {
        Self { gate, kinds }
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
                    Entry::Vacant(entry) => *entry.insert(
                        self.gate
                            .records(tenant_id, event.occurred_at)
                            .await
                            .context(AUDIT_FAILURE)?,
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
            if recorded.0.contains(&event.id) {
                Entity::insert(audit_row(event, tenant_id))
                    .on_conflict(OnConflict::column(Column::EventId).do_nothing().to_owned())
                    .exec_without_returning(transaction)
                    .await
                    .context(AUDIT_FAILURE)?;
            }
            Ok(Applied::Done)
        })
    }

    fn committed<'a>(
        &'a self,
        _database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Ok(())))
    }

    fn resync<'a>(
        &'a self,
        _database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(ready(Ok(())))
    }
}

const AUDIT_FAILURE: HandlerFailure = HandlerFailure {
    code: APPLY_FAILED,
    step: None,
};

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
