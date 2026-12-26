use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::slice::from_ref;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use futures_util::future::{BoxFuture, ready};
use lorebay_auth::notification_accounts_in;
use lorebay_core::{
    Applied, ChangeConsumer, Event, EventScopes, HOLDER_ACCOUNT_ID, HandlerVersion, Hint, LiveBus,
    LogHandler, REQUEST_HELD, REQUEST_HOLD_TAKEN_BACK, REQUEST_OPENED, RESYNC_KIND, Scope, Start,
};
use lorebay_database::{Database, WriteError};
use lorebay_jobs::LeaseKey;
use lorebay_types::Parts;
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

pub const LIVE_HINTS_CONSUMER: &str = "live_hints";
pub const LIVE_HINTS_HANDLER_VERSION: i32 = 3;
pub const LIVE_HINTS_LEASE: LeaseKey = LeaseKey::new(5);
/// Hints the pages that read Core: each event's space, live view, tenant or account scope, by the object's kind.
pub struct LiveHintConsumer {
    bus: Arc<dyn LiveBus>,
    kinds: BTreeMap<String, Vec<i16>>,
    reload_after: Duration,
}

impl fmt::Debug for LiveHintConsumer {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("LiveHintConsumer")
            .finish_non_exhaustive()
    }
}

impl LiveHintConsumer {
    /// `kinds` maps each event kind to the schema versions it reads during ordinary apply.
    /// A holder further behind than `reload_after` skips to the head and resyncs every stream.
    pub fn new(
        bus: Arc<dyn LiveBus>,
        kinds: BTreeMap<String, Vec<i16>>,
        reload_after: Duration,
    ) -> Self {
        Self {
            bus,
            kinds,
            reload_after,
        }
    }
}

impl ChangeConsumer for LiveHintConsumer {
    fn name(&self) -> &str {
        LIVE_HINTS_CONSUMER
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for LiveHintConsumer {
    fn handler_version(&self) -> HandlerVersion {
        HandlerVersion {
            library: LIVE_HINTS_HANDLER_VERSION,
            host: 0,
        }
    }

    fn lease_key(&self) -> LeaseKey {
        LIVE_HINTS_LEASE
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
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        Box::pin(ready(Ok(Parts::default())))
    }

    fn apply<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        event: &'a Event,
        _read: &'a Parts,
        _after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            let kind = hint_kind(event.object());
            let mut kinds = BTreeSet::from([kind.to_owned()]);
            if matches!(
                event.kind.as_str(),
                "knowledge.out_of_date" | "knowledge.taken_back"
            ) {
                kinds.insert("requests".to_owned());
            }
            if event.kind == "tenant.deleted" {
                kinds.insert(crate::ACCESS_KIND.to_owned());
            }
            let accounts = added_member_accounts(transaction, from_ref(event)).await?;
            let hints: Vec<_> = targets(event, &accounts)
                .into_iter()
                .map(|scope| Hint::builder().scope(scope).kinds(kinds.clone()).build())
                .collect();
            self.bus.publish(transaction, &hints).await?;
            Ok(Applied::Done)
        })
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        self.bus.drain(database, Duration::ZERO)
    }

    fn resync<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let accounts = added_member_accounts(database.connection(), events).await?;
            let scopes: BTreeSet<_> = events
                .iter()
                .flat_map(|event| targets(event, &accounts))
                .collect();
            let hints: Vec<_> = scopes
                .into_iter()
                .map(|scope| hint(scope, RESYNC_KIND))
                .collect();
            if hints.is_empty() {
                return Ok(());
            }
            database
                .write(async |tx| self.bus.publish(tx, &hints).await.map_err(PublishFailure))
                .await
                .map_err(|error| match error {
                    WriteError::Database(error) => error.into(),
                    WriteError::Operation(PublishFailure(error)) => error,
                    WriteError::Timeout(error) => error.into(),
                })?;
            self.bus.drain(database, Duration::ZERO).await
        })
    }

    fn skip_after(&self) -> Option<Duration> {
        Some(self.reload_after)
    }

    fn skipped<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        _scopes: &'a EventScopes,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            // The bounded tenant and space list cannot account for account and live-view scopes.
            self.bus
                .publish(transaction, &[hint(Scope::All, RESYNC_KIND)])
                .await
        })
    }
}

// The write boundary would normalize a bus-supplied timeout before we can return the original error.
#[derive(Debug, Error)]
#[error("{0}")]
struct PublishFailure(anyhow::Error);

fn hint(scope: Scope, kind: &str) -> Hint {
    Hint {
        scope,
        kinds: [kind.to_owned()].into(),
    }
}

fn hint_kind(object: &str) -> &str {
    match object {
        "agent" | "agent_sign_in" => "agents",
        "comment" => "comments",
        "figure" => "figures",
        "file" => "files",
        "goal" => "goals",
        "member" | "person" => "members",
        "pin" => "pins",
        "request" => "requests",
        "space" => "spaces",
        "task" => "tasks",
        _ => object,
    }
}

fn added_member_person(event: &Event) -> Option<(Uuid, Uuid)> {
    if event.kind != "member.added" {
        return None;
    }
    let tenant_id = event.tenant_id?;
    let record = event.refs.record.as_ref()?;
    (record.kind == "person").then_some((tenant_id, record.id))
}

async fn added_member_accounts(
    connection: &impl ConnectionTrait,
    events: &[Event],
) -> Result<BTreeMap<(Uuid, Uuid), Uuid>> {
    let mut by_tenant = BTreeMap::<Uuid, Vec<Uuid>>::new();
    for (tenant_id, person_id) in events.iter().filter_map(added_member_person) {
        by_tenant.entry(tenant_id).or_default().push(person_id);
    }
    let mut resolved = BTreeMap::new();
    for (tenant_id, person_ids) in by_tenant {
        let accounts = notification_accounts_in(connection, tenant_id, &person_ids).await?;
        for (person_id, account_id) in accounts {
            resolved.insert((tenant_id, person_id), account_id);
        }
    }
    Ok(resolved)
}

fn targets(event: &Event, accounts: &BTreeMap<(Uuid, Uuid), Uuid>) -> Vec<Scope> {
    let Some(tenant_id) = event.tenant_id else {
        return event
            .account_id
            .map(|account_id| Scope::Account { account_id })
            .into_iter()
            .collect();
    };
    // No read changes, and a hint would tell others when the person opened it.
    if event.kind == REQUEST_OPENED.name {
        return Vec::new();
    }
    // A held decision is its holder's alone: no shared page changes until it settles.
    if [REQUEST_HELD.name, REQUEST_HOLD_TAKEN_BACK.name].contains(&event.kind.as_str()) {
        return event
            .metadata
            .get(HOLDER_ACCOUNT_ID)
            .and_then(Value::as_str)
            .and_then(|id| Uuid::parse_str(id).ok())
            .map(|account_id| Scope::Account { account_id })
            .into_iter()
            .collect();
    }
    let mut scopes = Vec::new();
    if let Some(space_id) = event.refs.space_id {
        scopes.push(Scope::Space {
            tenant_id,
            space_id,
        });
    }
    if let Some((tenant_id, person_id)) = added_member_person(event)
        && let Some(&account_id) = accounts.get(&(tenant_id, person_id))
    {
        scopes.push(Scope::Account { account_id });
    }
    let outermost = event.refs.outermost.as_ref().or(event.refs.record.as_ref());
    if let Some(record) = outermost.filter(|record| matches!(record.kind.as_str(), "goal" | "task"))
    {
        scopes.push(Scope::LiveView {
            tenant_id,
            object_id: record.id,
        });
    }
    if scopes.is_empty() {
        scopes.push(Scope::Tenant { tenant_id });
    }
    scopes
}
