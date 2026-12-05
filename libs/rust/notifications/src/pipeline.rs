use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_core::{
    Applied, ChangeConsumer, Event, HandlerVersion, Hint, LiveBus, LogHandler, RESYNC_KIND, Scope,
    Start,
};
use lorebay_database::{Database, WriteError};
use lorebay_jobs::LeaseKey;
use lorebay_types::{Clock, Parts, Surface, SystemClock};
use sea_orm::DatabaseTransaction;
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::code_allocation::{CodeRequest, assign_codes, lock_code_accounts, reserved_codes};
use crate::digest::reschedule_digest;
use crate::repository::notification::NotificationRows;
use crate::{
    DEFAULT_DIGEST_TIMER, NoNotifier, NotificationPreferences, Notifier, NotifierCapabilities,
    RecipientDirectory, TypeRegistry,
};

use self::effects::{DeliveryEffects, write_deliveries, write_relay_items};
use self::projection::Projection;
use self::recipients::prepare;

pub const NOTIFICATIONS_LEASE: LeaseKey = LeaseKey::new(3);
pub const NOTIFICATIONS_CONSUMER: &str = "notifications";
/// Raised by hand whenever what the consumer writes changes, including when a type is added.
pub const NOTIFICATIONS_HANDLER_VERSION: i32 = 2;
/// The active generation of updates. A rebuild writes the next.
pub const NOTIFICATIONS_GENERATION: i32 = 1;
pub const INBOX_KIND: &str = "inbox";

// TODO(#355): register with the server's types, directory, bus and release gates.
/// Turns events into Inbox updates and delivery intents for each moment's recipients.
pub struct NotificationConsumer {
    registry: Arc<TypeRegistry>,
    versions: BTreeMap<String, Vec<i16>>,
    settings: PipelineSettings,
}

#[derive(Clone, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct PipelineSettings {
    pub directory: Arc<dyn RecipientDirectory>,
    pub bus: Arc<dyn LiveBus>,
    pub released: Arc<dyn Fn(Surface) -> bool + Send + Sync>,
    /// The Host's part of the handler version, from its notification types.
    #[builder(default = 0)]
    pub host_handler_version: i32,
    #[builder(default = NoNotifier.capabilities())]
    pub notifier: NotifierCapabilities,
    #[builder(default = Arc::new(SystemClock))]
    pub clock: Arc<dyn Clock>,
    #[builder(default = DEFAULT_DIGEST_TIMER)]
    pub digest_timer: Duration,
}

#[derive(Debug, Error)]
#[error("{0}")]
// The write boundary would normalize a bus-supplied timeout before we can return the Host's error.
pub(crate) struct BusPublish(pub(crate) anyhow::Error);

impl NotificationConsumer {
    pub fn new(registry: Arc<TypeRegistry>, settings: PipelineSettings) -> Self {
        let versions = registry.kinds_with(&[(PROFILE_CHANGE, 1)]);
        Self {
            registry,
            versions,
            settings,
        }
    }
}

impl Debug for PipelineSettings {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PipelineSettings")
            .field("host_handler_version", &self.host_handler_version)
            .finish_non_exhaustive()
    }
}

impl ChangeConsumer for NotificationConsumer {
    fn name(&self) -> &str {
        NOTIFICATIONS_CONSUMER
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        Some(self)
    }
}

impl LogHandler for NotificationConsumer {
    fn handler_version(&self) -> HandlerVersion {
        HandlerVersion {
            library: NOTIFICATIONS_HANDLER_VERSION,
            host: self.settings.host_handler_version,
        }
    }

    fn lease_key(&self) -> LeaseKey {
        NOTIFICATIONS_LEASE
    }

    fn start(&self) -> Start {
        Start::Head
    }

    fn versions(&self, kind: &str) -> Option<&[i16]> {
        self.versions.get(kind).map(Vec::as_slice)
    }

    fn read<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<Parts>> {
        Box::pin(async move {
            let prepared = prepare(database, &self.registry, &self.settings, events).await?;
            let mut parts = Parts::default();
            parts.insert(Arc::new(prepared));
            Ok(parts)
        })
    }

    fn apply<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        event: &'a Event,
        read: &'a Parts,
        after: Option<Uuid>,
    ) -> BoxFuture<'a, Result<Applied>> {
        Box::pin(async move {
            let prepared = read
                .get::<Arc<Recipients>>()
                .context("missing prepared notifications")?;
            let now = DateTime::from(self.settings.clock.now());
            // Even when the first event is a no-op, this transaction owns the whole prefix.
            let prefix_codes = if prepared.order.first() == Some(&event.id) {
                let (requests, accounts) = prepared.prefix_requests(after);
                lock_code_accounts(transaction, &accounts, now).await?;
                Some(assign_codes(transaction, &requests, now).await?)
            } else {
                None
            };
            if let Some(account) = prepared.profiles.get(&event.id)
                && after.is_none()
            {
                reschedule_digest(
                    transaction,
                    *account,
                    prepared.zones.get(account),
                    self.settings.digest_timer,
                    now,
                )
                .await?;
            }
            let Some(update) = prepared.by_event.get(&event.id) else {
                return Ok(Applied::Done);
            };
            let (recipients, progress) = prepared.part(update, after);
            let codes = match prefix_codes {
                Some(codes) => codes,
                // Parts can be reused by callers. Read actual reservations in this write.
                None => {
                    let requests: Vec<_> = update.requests(recipients.clone()).collect();
                    reserved_codes(transaction, requests.iter()).await?
                }
            };
            let inserted =
                write_updates(transaction, update, recipients.clone(), &codes, now).await?;
            write_deliveries(
                transaction,
                update,
                recipients.clone(),
                &prepared.preferences,
                now,
            )
            .await?;
            write_relay_items(transaction, update, recipients, &prepared.zones).await?;
            publish(&*self.settings.bus, transaction, inserted, INBOX_KIND).await?;
            Ok(progress)
        })
    }

    fn committed<'a>(
        &'a self,
        database: &'a Database,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        self.settings.bus.drain(database, Duration::ZERO)
    }

    fn resync<'a>(
        &'a self,
        database: &'a Database,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let event_ids: Vec<_> = events
                .iter()
                .map(|event| event.id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            if event_ids.is_empty() {
                return Ok(());
            }
            let rows = NotificationRows::new(database.connection());
            let mut after = None;
            loop {
                let accounts = rows.recovery_accounts(&event_ids, after).await?;
                let Some(&last_account) = accounts.last() else {
                    break;
                };
                after = Some(last_account);
                resync_page(database, &*self.settings.bus, accounts).await?;
            }
            Ok(())
        })
    }
}

pub(crate) async fn publish(
    bus: &dyn LiveBus,
    transaction: &DatabaseTransaction,
    accounts: impl IntoIterator<Item = Uuid>,
    kind: &str,
) -> Result<()> {
    let hints: Vec<_> = accounts
        .into_iter()
        .map(|account_id| Hint {
            scope: Scope::Account { account_id },
            kinds: BTreeSet::from([kind.to_owned()]),
        })
        .collect();
    if !hints.is_empty() {
        bus.publish(transaction, &hints).await?;
    }
    Ok(())
}

mod effects;
mod projection;
mod recipients;

const PROFILE_CHANGE: &str = "person.changed";

struct Recipients {
    order: Vec<Uuid>,
    by_event: HashMap<Uuid, PreparedUpdate>,
    deleting: HashSet<Uuid>,
    profiles: HashMap<Uuid, Uuid>,
    preferences: HashMap<Uuid, NotificationPreferences>,
    zones: HashMap<Uuid, TimeZone>,
}

struct PreparedUpdate {
    projection: Projection,
    delivery: DeliveryEffects,
    recipients: Vec<Recipient>,
    part_limit: usize,
}

#[derive(Clone, Copy)]
struct Recipient {
    id: Uuid,
    notification_id: Uuid,
    tenant_id: Option<Uuid>,
    person_id: Option<Uuid>,
    personal: Option<(Uuid, Uuid)>,
}

impl Recipient {
    fn inbox_scope(&self) -> (Option<Uuid>, Option<Uuid>) {
        self.personal
            .map_or((self.tenant_id, self.person_id), |(tenant, person)| {
                (Some(tenant), Some(person))
            })
    }
}

impl Recipients {
    fn prefix_requests(&self, after: Option<Uuid>) -> (Vec<CodeRequest>, BTreeSet<Uuid>) {
        let mut requests = Vec::new();
        let mut accounts = BTreeSet::new();
        for (index, id) in self.order.iter().enumerate() {
            let Some(update) = self.by_event.get(id) else {
                continue;
            };
            let after = if index == 0 { after } else { None };
            let (recipients, progress) = self.part(update, after);
            requests.extend(update.requests(recipients.clone()));
            accounts.extend(
                update
                    .relay_people(recipients)
                    .map(|(person, _, _)| person.id),
            );
            if matches!(progress, Applied::Part { .. }) {
                break;
            }
        }
        accounts.extend(requests.iter().map(|request| request.account_id));
        (requests, accounts)
    }

    fn part<'a>(
        &'a self,
        update: &'a PreparedUpdate,
        after: Option<Uuid>,
    ) -> (impl Iterator<Item = &'a Recipient> + Clone, Applied) {
        let (part, progress) = partition(&update.recipients, after, update.part_limit);
        (
            part.iter().filter(|recipient| {
                update.delivery.addressed || !self.deleting.contains(&recipient.id)
            }),
            progress,
        )
    }
}

impl PreparedUpdate {
    fn requests<'a>(
        &'a self,
        recipients: impl Iterator<Item = &'a Recipient> + 'a,
    ) -> impl Iterator<Item = CodeRequest> + 'a {
        recipients
            .filter(|_| self.projection.kind.is_some())
            .map(|recipient| CodeRequest {
                account_id: recipient.id,
                notification_id: recipient.notification_id,
                occurred_at: self.projection.occurred_at,
            })
    }
}

fn partition(
    recipients: &[Recipient],
    after: Option<Uuid>,
    limit: usize,
) -> (&[Recipient], Applied) {
    let start = recipients.partition_point(|recipient| Some(recipient.id) <= after);
    let remaining = &recipients[start..];
    if remaining.len() <= limit {
        return (remaining, Applied::Done);
    }
    let part = &remaining[..limit];
    let last_recipient = part[limit - 1].id;
    (part, Applied::Part { last_recipient })
}

async fn resync_page(database: &Database, bus: &dyn LiveBus, accounts: Vec<Uuid>) -> Result<()> {
    database
        .write(async |tx| {
            publish(bus, tx, accounts, RESYNC_KIND)
                .await
                .map_err(BusPublish)
        })
        .await
        .map_err(|error| match error {
            WriteError::Database(error) => error.into(),
            WriteError::Operation(BusPublish(error)) => error,
            WriteError::Timeout(error) => error.into(),
        })?;
    bus.drain(database, Duration::ZERO).await
}

async fn write_updates<'a>(
    transaction: &DatabaseTransaction,
    update: &PreparedUpdate,
    recipients: impl Iterator<Item = &'a Recipient>,
    codes: &HashMap<Uuid, String>,
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>> {
    if update.projection.kind.is_none() {
        return Ok(Vec::new());
    }
    let rows = recipients
        .map(|recipient| {
            let code = codes
                .get(&recipient.notification_id)
                .context("missing notification code reservation")?;
            Ok(update.projection.row(recipient, code, now))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(NotificationRows::new(transaction)
        .insert_many(&rows)
        .await?)
}
