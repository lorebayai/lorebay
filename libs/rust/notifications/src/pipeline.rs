use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_core::{
    Applied, COMMENT_DELETED, COMMENT_EDITED, COMMENT_REMOVED, COMMENTS_SURFACE, ChangeConsumer,
    Event, HandlerFailure, HandlerVersion, Hint, LiveBus, LogHandler, RESYNC_KIND, Scope, Start,
    drain_in_steps,
};
use lorebay_database::{Database, WriteError};
use lorebay_jobs::{JobContext, LeaseKey};
use lorebay_storage::Scope as ErasureScope;
use lorebay_types::{Clock, Parts, Surface, SystemClock};
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::code_allocation::{CodeRequest, assign_codes, lock_code_accounts, reserved_codes};
use crate::digest::reschedule_digest;
use crate::entity::notification;
use crate::erasure::{RowScopes, deleted_scopes, is_deleted};
use crate::generation::{FIRST_GENERATION, Standing, held_standing, standing};
use crate::repository::notification::NotificationRows;
use crate::retention::hold_disappeared;
use crate::{
    EmailSettings, Instance, InstanceRole, NoNotifier, NotificationHistory,
    NotificationPreferences, Notifier, NotifierCapabilities, RecipientDirectory, TypeRegistry,
};

use self::effects::{DeliveryEffects, write_deliveries, write_relay_items};
use self::projection::Projection;
use self::recipients::prepare;

pub const NOTIFICATIONS_LEASE: LeaseKey = LeaseKey::new(3);
pub const NOTIFICATIONS_CONSUMER: &str = "notifications";
/// Each change to what the consumer writes adds a sorted line, including a type added or a revert.
/// Never remove a line or change the fixed base: the version must never go down.
/// Use a specific area-and-effect kebab-case label, such as `space-archived-updates`,
/// never a generic `fix`, `new-type` or `email`: git merges identical added lines into
/// one, which would put two changes under one raise. Insert at the sorted place, not the end.
const NOTIFICATIONS_HANDLER_CHANGES: &[&str] = &[
    "comment-mention-updates-and-quotes",
    "comment-text-removal-by-owners",
    "digest-title-and-email-logo",
    "direct-task-results-on-finish",
    "email-sending-mode-and-immediate-waiting-email",
    "erasure-tombstones-and-purges",
    "export-ready-email",
    "goal-health-and-org-departure-updates",
    "goal-health-recovery-notices-on-track",
    "goal-ready-to-confirm-updates",
    "held-answer-not-sent-updates",
    "knowledge-proposal-ended-on-removal",
    "knowledge-review-wait-and-redo",
    "named-agents-apart-from-tool-connections",
    "previous-verified-addresses-kept",
    "proposal-and-demotion-outcomes",
    "queued-email-and-scheduled-copies",
    "relayed-decision-copies-and-agent-sentence",
    "relayed-decisions-in-your-name",
    "resolved-request-reply-updates-and-email",
    "setup-links-through-confirm-links",
    "space-archived-updates",
    "space-owner-addition-and-succession-updates",
    "space-owner-promotion-updates",
    "space-task-knowledge-agent-and-token-moments",
    "sponsor-result-verdicts",
    "sponsor-reused-credential-sign-in-ends",
    "sponsor-unused-sign-in-and-disconnect-updates",
    "stopped-account-quiet-and-agent-owner-name",
    "unused-sign-in-and-own-disconnect-moments",
    "waiting-request-email-and-reminder",
    "work-cleanup-when-access-ends",
];
const _: () = assert!(sorted_unique(NOTIFICATIONS_HANDLER_CHANGES));

pub const NOTIFICATIONS_HANDLER_VERSION: i32 = 3 + NOTIFICATIONS_HANDLER_CHANGES.len() as i32;
pub const INBOX_KIND: &str = "inbox";

/// Turns events into Inbox updates and delivery intents for each moment's recipients.
/// Its Inbox hints drain after commit, and recovery resyncs from committed scopes.
pub struct NotificationConsumer {
    registry: Arc<TypeRegistry>,
    versions: BTreeMap<String, Vec<i16>>,
    settings: PipelineSettings,
    instance: Instance,
    name: String,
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
    #[builder(default = NotificationHistory::default())]
    pub history: NotificationHistory,
    #[builder(default = EmailSettings::default())]
    pub emails: EmailSettings,
}

#[derive(Debug, Error)]
#[error("{0}")]
// The write boundary would normalize a bus-supplied timeout before we can return the Host's error.
pub(crate) struct BusPublish(pub(crate) anyhow::Error);

impl NotificationConsumer {
    /// Builds generation 1's active instance.
    pub fn new(registry: Arc<TypeRegistry>, settings: PipelineSettings) -> Self {
        let instance = Instance {
            generation: FIRST_GENERATION,
            role: InstanceRole::Active,
        };
        Self::for_instance(registry, settings, instance)
    }

    /// Builds one instance's consumer, as `notification_instances` lists it.
    pub fn for_instance(
        registry: Arc<TypeRegistry>,
        settings: PipelineSettings,
        instance: Instance,
    ) -> Self {
        let versions = registry.kinds_with(&[
            (PROFILE_CHANGE, 1),
            (COMMENT_DELETED.name, COMMENT_DELETED.version),
            (COMMENT_REMOVED.name, COMMENT_REMOVED.version),
        ]);
        Self {
            registry,
            versions,
            settings,
            name: instance.consumer(),
            instance,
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
        &self.name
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
        self.instance.lease_key()
    }

    fn job_key(&self) -> Option<&str> {
        Some(self.instance.job_key())
    }

    fn start(&self) -> Start {
        match self.instance.role {
            InstanceRole::Active => Start::Head,
            InstanceRole::Building => Start::Backfill,
        }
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
            // An active instance delivers every event, so it fails at the read; a building one fails in `apply` only where it delivers.
            if self.instance.role == InstanceRole::Active {
                prepared.check_previous()?;
            }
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
            let gate = self.gate(transaction, event).await?;
            if gate == Gate::Fenced {
                return Ok(Applied::Done);
            }
            if gate == Gate::Active && after.is_none() {
                self.publish_comment_change(transaction, event).await?;
            }
            let prepared = read
                .get::<Arc<Recipients>>()
                .context("missing prepared notifications")?;
            let now = DateTime::from(self.settings.clock.now());
            // Even when the first event is a no-op, this transaction owns the whole prefix.
            let prefix = if prepared.order.first() == Some(&event.id) {
                let emails = &self.settings.emails;
                let rest = self.settings.history.short_code_rest;
                Some(
                    prepared
                        .claim_prefix(transaction, after, emails, (now, rest))
                        .await?,
                )
            } else {
                None
            };
            if let Some(account) = prepared.profiles.get(&event.id)
                && after.is_none()
                && gate.delivers()
            {
                reschedule_digest(
                    transaction,
                    *account,
                    prepared.zones.get(account),
                    &self.settings.emails,
                    now,
                )
                .await?;
            }
            let Some(update) = prepared.by_event.get(&event.id) else {
                return Ok(Applied::Done);
            };
            let (recipients, progress) = prepared.part(update, after);
            let (kept, codes) = match prefix {
                Some((deleted, codes)) => (update.kept(recipients, &deleted), codes),
                // Parts can be reused by callers; read deletions and reservations in this write.
                None => update.reserve(transaction, recipients).await?,
            };
            let rows = update.rows(kept.inbox.iter(), &codes, self.instance.generation, now)?;
            let inserted = NotificationRows::new(transaction)
                .insert_many(&rows)
                .await?;
            if gate.delivers() {
                let timing = (now, &self.settings.emails);
                update
                    .deliver(transaction, &kept, &prepared, timing)
                    .await?;
            }
            if gate == Gate::Active {
                publish(&*self.settings.bus, transaction, inserted, INBOX_KIND).await?;
            }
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

    fn committed_in_job<'a>(
        &'a self,
        context: &'a JobContext,
        _events: &'a [Event],
    ) -> BoxFuture<'a, Result<bool>> {
        let cutoff = Utc::now();
        Box::pin(async move { drain_in_steps(&*self.settings.bus, context, cutoff).await })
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
            // A building instance's updates are not read yet.
            if event_ids.is_empty() || !self.serves_inbox(database).await? {
                return Ok(());
            }
            let rows = NotificationRows::new(database.connection());
            let mut after = None;
            loop {
                let accounts = rows
                    .recovery_accounts(&event_ids, after, self.settings.emails.fan_out)
                    .await?;
                let Some(&last_account) = accounts.last() else {
                    break;
                };
                after = Some(last_account);
                resync_page(database, &*self.settings.bus, accounts).await?;
            }
            for comment in events
                .iter()
                .filter_map(changed_comment)
                .collect::<BTreeSet<_>>()
            {
                self.resync_comment(database, comment).await?;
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
            let event_ids: Vec<_> = events
                .iter()
                .map(|event| event.id)
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect();
            if event_ids.is_empty() || !context.step(self.serves_inbox(context.database())).await? {
                return Ok(true);
            }
            if !self.resync_events_in_job(context, &event_ids).await? {
                return Ok(false);
            }
            for comment in events
                .iter()
                .filter_map(changed_comment)
                .collect::<BTreeSet<_>>()
            {
                if !self.resync_comment_in_job(context, comment).await? {
                    return Ok(false);
                }
            }
            Ok(true)
        })
    }
}

fn changed_comment(event: &Event) -> Option<(Uuid, Uuid, Uuid)> {
    if ![COMMENT_EDITED, COMMENT_DELETED, COMMENT_REMOVED]
        .iter()
        .any(|kind| event.kind == kind.name && event.schema_version == kind.version)
    {
        return None;
    }
    let comment = event.refs.record.as_ref().filter(|r| r.kind == "comment")?;
    let record = event.metadata.get("record_id")?.as_str()?.parse().ok()?;
    Some((event.tenant_id?, record, comment.id))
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

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct PreparedView {
    projection: Projection,
    delivery: DeliveryEffects,
}

struct PreparedUpdate {
    primary: Option<PreparedView>,
    relayed: Option<(PreparedView, Uuid)>,
    recipients: Vec<Recipient>,
    part_limit: usize,
    // People whose copy of this question repeats an open one: they get no intent, so the agent's hour counts nothing.
    identical: HashSet<Uuid>,
}

// A Personal-namespace update sits outside the event's tenant, where batched intents, batching windows and relay items sit.
struct Kept {
    inbox: Vec<Recipient>,
    event_tenant: Vec<Recipient>,
}

/// What one event's apply writes, by where the instance stands.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Gate {
    /// Active, or building and since switched: updates, deliveries, the digest schedule and Inbox hints.
    Active,
    /// Building, past the active instance's position: updates, deliveries and the digest schedule.
    Ahead,
    /// Retired or removed: nothing.
    Fenced,
    /// Building, at or before the active instance's position: updates only.
    Replay,
}

#[derive(Clone, Copy)]
struct Recipient {
    id: Uuid,
    notification_id: Uuid,
    tenant_id: Option<Uuid>,
    person_id: Option<Uuid>,
    personal: Option<(Uuid, Uuid)>,
    view: View,
}

#[derive(Clone, Copy, Eq, PartialEq)]
enum View {
    Primary,
    Relayed,
}

impl Gate {
    fn delivers(self) -> bool {
        matches!(self, Self::Active | Self::Ahead)
    }
}

impl NotificationConsumer {
    async fn resync_comment(&self, database: &Database, comment: (Uuid, Uuid, Uuid)) -> Result<()> {
        let rows = NotificationRows::new(database.connection());
        let mut after = None;
        loop {
            let accounts = rows
                .mention_accounts(comment, after, self.settings.emails.fan_out)
                .await?;
            let Some(&last_account) = accounts.last() else {
                return Ok(());
            };
            after = Some(last_account);
            resync_page(database, &*self.settings.bus, accounts).await?;
        }
    }

    async fn resync_events_in_job(&self, context: &JobContext, event_ids: &[Uuid]) -> Result<bool> {
        let database = context.database();
        let mut after = None;
        while !context.is_stopping() {
            let accounts = context
                .step(
                    NotificationRows::new(database.connection()).recovery_accounts(
                        event_ids,
                        after,
                        self.settings.emails.fan_out,
                    ),
                )
                .await?;
            let Some(&last_account) = accounts.last() else {
                return Ok(true);
            };
            after = Some(last_account);
            if !resync_page_in_job(context, &*self.settings.bus, accounts).await? {
                return Ok(false);
            }
        }
        Ok(false)
    }

    async fn resync_comment_in_job(
        &self,
        context: &JobContext,
        comment: (Uuid, Uuid, Uuid),
    ) -> Result<bool> {
        let database = context.database();
        let mut after = None;
        while !context.is_stopping() {
            let accounts = context
                .step(
                    NotificationRows::new(database.connection()).mention_accounts(
                        comment,
                        after,
                        self.settings.emails.fan_out,
                    ),
                )
                .await?;
            let Some(&last_account) = accounts.last() else {
                return Ok(true);
            };
            after = Some(last_account);
            if !resync_page_in_job(context, &*self.settings.bus, accounts).await? {
                return Ok(false);
            }
        }
        Ok(false)
    }

    async fn publish_comment_change(
        &self,
        transaction: &DatabaseTransaction,
        event: &Event,
    ) -> Result<()> {
        let Some(comment) =
            changed_comment(event).filter(|_| (self.settings.released)(COMMENTS_SURFACE))
        else {
            return Ok(());
        };
        let rows = NotificationRows::new(transaction);
        let mut after = None;
        loop {
            let accounts = rows
                .mention_accounts(comment, after, self.settings.emails.fan_out)
                .await?;
            let Some(&last_account) = accounts.last() else {
                return Ok(());
            };
            after = Some(last_account);
            publish(&*self.settings.bus, transaction, accounts, INBOX_KIND).await?;
        }
    }

    async fn gate(&self, transaction: &DatabaseTransaction, event: &Event) -> Result<Gate, DbErr> {
        // A retired active instance needs no read: its raised epoch refuses the commit.
        if self.instance.role == InstanceRole::Active {
            return Ok(Gate::Active);
        }
        // The shared row lock makes a switch wait for this batch to commit, so the switch's resync follows its updates.
        let gate = match held_standing(transaction, self.instance.generation).await? {
            Standing::Active => Gate::Active,
            // The active instance may commit this event after this read; the intent, window and relay item keys keep one each.
            // An active instance with no saved position starts at the log head, so no event here is past it.
            Standing::Building { active } if active.is_some_and(|at| event.position > at) => {
                Gate::Ahead
            }
            Standing::Building { .. } => Gate::Replay,
            Standing::Retired => Gate::Fenced,
        };
        Ok(gate)
    }

    async fn serves_inbox(&self, database: &Database) -> Result<bool, DbErr> {
        Ok(self.instance.role == InstanceRole::Active
            || standing(database.connection(), self.instance.generation).await? == Standing::Active)
    }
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
    fn check_previous(&self) -> Result<(), HandlerFailure> {
        self.by_event
            .values()
            .flat_map(PreparedUpdate::views)
            .try_for_each(|view| view.delivery.check_previous())
    }

    async fn claim_prefix(
        &self,
        transaction: &DatabaseTransaction,
        after: Option<Uuid>,
        emails: &EmailSettings,
        (now, code_rest): (DateTime<Utc>, Duration),
    ) -> Result<(HashSet<ErasureScope>, HashMap<Uuid, String>)> {
        let rows: Vec<_> = self
            .prefix(after)
            .into_iter()
            .flat_map(|(update, recipients)| {
                recipients
                    .into_iter()
                    .flat_map(|recipient| update.scopes(recipient))
            })
            .collect();
        let deleted = deleted_scopes(transaction, &rows).await?;
        let (requests, accounts) = self.prefix_requests(after, &deleted);
        // Storage's purge wait outlasts the tombstone's write and this one, so the account's purge removes a counter made here.
        lock_code_accounts(transaction, &accounts, now).await?;
        let codes = assign_codes(transaction, &requests, emails, (now, code_rest)).await?;
        Ok((deleted, codes))
    }

    fn prefix(&self, after: Option<Uuid>) -> Vec<(&PreparedUpdate, Vec<&Recipient>)> {
        let mut parts = Vec::new();
        for (index, id) in self.order.iter().enumerate() {
            let Some(update) = self.by_event.get(id) else {
                continue;
            };
            let after = if index == 0 { after } else { None };
            let (recipients, progress) = self.part(update, after);
            parts.push((update, recipients.collect()));
            if matches!(progress, Applied::Part { .. }) {
                break;
            }
        }
        parts
    }

    fn prefix_requests(
        &self,
        after: Option<Uuid>,
        deleted: &HashSet<ErasureScope>,
    ) -> (Vec<CodeRequest>, BTreeSet<Uuid>) {
        let mut requests = Vec::new();
        let mut accounts = BTreeSet::new();
        for (update, recipients) in self.prefix(after) {
            let kept = update.kept(recipients.into_iter(), deleted);
            requests.extend(update.requests(kept.inbox.iter()));
            accounts.extend(
                update
                    .relay_people(kept.event_tenant.iter())
                    .map(|(person, _, _)| person.id),
            );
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
                update
                    .view(recipient)
                    .is_some_and(|view| view.delivery.addressed())
                    || !self.deleting.contains(&recipient.id)
            }),
            progress,
        )
    }
}

impl PreparedUpdate {
    async fn deliver(
        &self,
        transaction: &DatabaseTransaction,
        kept: &Kept,
        prepared: &Recipients,
        timing: (DateTime<Utc>, &EmailSettings),
    ) -> Result<()> {
        for view in self.views() {
            let kept = self.for_view(kept, view);
            write_deliveries(
                transaction,
                view,
                &kept,
                (&prepared.preferences, &self.identical),
                timing,
            )
            .await?;
            write_relay_items(transaction, view, kept.event_tenant.iter(), &prepared.zones).await?;
        }
        Ok(())
    }

    fn views(&self) -> impl Iterator<Item = &PreparedView> {
        self.primary
            .iter()
            .chain(self.relayed.iter().map(|(view, _)| view))
    }

    fn view(&self, recipient: &Recipient) -> Option<&PreparedView> {
        match recipient.view {
            View::Primary => self.primary.as_ref(),
            View::Relayed => self.relayed.as_ref().map(|(view, _)| view),
        }
    }

    fn for_view(&self, kept: &Kept, view: &PreparedView) -> Kept {
        let belongs = |recipient: &&Recipient| {
            self.view(recipient)
                .is_some_and(|own| own.projection.type_key == view.projection.type_key)
        };
        Kept {
            inbox: kept.inbox.iter().filter(belongs).copied().collect(),
            event_tenant: kept.event_tenant.iter().filter(belongs).copied().collect(),
        }
    }

    fn relay_people<'a>(
        &'a self,
        recipients: impl Iterator<Item = &'a Recipient> + 'a,
    ) -> impl Iterator<Item = (&'a Recipient, Uuid, Uuid)> + 'a {
        recipients
            .filter(|recipient| {
                self.view(recipient)
                    .is_some_and(|view| view.delivery.relay.enabled())
            })
            .filter_map(|recipient| Some((recipient, recipient.tenant_id?, recipient.person_id?)))
    }

    fn row_scopes(&self, recipient: &Recipient) -> Option<RowScopes> {
        let view = self.view(recipient)?;
        let (tenant_id, _) = recipient.inbox_scope();
        Some(
            RowScopes::builder()
                .tenant_id(tenant_id)
                .account_id((!view.delivery.addressed()).then_some(recipient.id))
                .space_id(view.projection.space_id)
                .record_id(view.projection.record_id)
                .outermost_id(view.projection.outermost_id)
                .build(),
        )
    }

    fn event_tenant_scopes(&self, recipient: &Recipient) -> Option<RowScopes> {
        let view = self.view(recipient)?;
        let row = self.row_scopes(recipient)?;
        let (inbox_tenant, _) = recipient.inbox_scope();
        let elsewhere = recipient.tenant_id != inbox_tenant;
        (elsewhere && view.delivery.writes_in_event_tenant()).then_some(RowScopes {
            tenant_id: recipient.tenant_id,
            ..row
        })
    }

    fn scopes(&self, recipient: &Recipient) -> impl Iterator<Item = RowScopes> + use<> {
        self.row_scopes(recipient)
            .into_iter()
            .chain(self.event_tenant_scopes(recipient))
    }

    fn kept<'a>(
        &self,
        recipients: impl Iterator<Item = &'a Recipient>,
        deleted: &HashSet<ErasureScope>,
    ) -> Kept {
        let inbox: Vec<_> = recipients
            .filter(|recipient| {
                self.row_scopes(recipient)
                    .is_some_and(|row| !is_deleted(row, deleted))
            })
            .copied()
            .collect();
        let event_tenant = inbox
            .iter()
            .filter(|recipient| {
                self.event_tenant_scopes(recipient)
                    .is_none_or(|row| !is_deleted(row, deleted))
            })
            .copied()
            .collect();
        Kept {
            inbox,
            event_tenant,
        }
    }

    async fn reserve<'a>(
        &self,
        transaction: &DatabaseTransaction,
        recipients: impl Iterator<Item = &'a Recipient>,
    ) -> Result<(Kept, HashMap<Uuid, String>)> {
        let recipients: Vec<_> = recipients.copied().collect();
        let rows: Vec<_> = recipients
            .iter()
            .flat_map(|recipient| self.scopes(recipient))
            .collect();
        let deleted = deleted_scopes(transaction, &rows).await?;
        let kept = self.kept(recipients.iter(), &deleted);
        let covered = recipients.iter().filter(|recipient| {
            self.row_scopes(recipient)
                .is_some_and(|row| is_deleted(row, &deleted))
        });
        // Codes assigned before the deletion committed stay held until retention frees them.
        let held = self
            .requests(covered)
            .map(|request| request.notification_id)
            .collect();
        hold_disappeared(transaction, held).await?;
        let requests: Vec<_> = self.requests(kept.inbox.iter()).collect();
        let codes = reserved_codes(transaction, requests.iter()).await?;
        Ok((kept, codes))
    }

    fn rows<'a>(
        &self,
        recipients: impl Iterator<Item = &'a Recipient>,
        codes: &HashMap<Uuid, String>,
        generation: i32,
        now: DateTime<Utc>,
    ) -> Result<Vec<notification::ActiveModel>> {
        recipients
            .filter(|recipient| {
                self.view(recipient)
                    .is_some_and(|view| view.projection.kind.is_some())
            })
            .map(|recipient| {
                let view = self.view(recipient).context("missing recipient view")?;
                let code = codes
                    .get(&recipient.notification_id)
                    .context("missing notification code reservation")?;
                Ok(view.projection.row(recipient, code, generation, now))
            })
            .collect()
    }

    fn requests<'a>(
        &'a self,
        recipients: impl Iterator<Item = &'a Recipient> + 'a,
    ) -> impl Iterator<Item = CodeRequest> + 'a {
        recipients.filter_map(|recipient| {
            let projection = &self.view(recipient)?.projection;
            projection.kind.as_ref()?;
            Some(CodeRequest {
                account_id: recipient.id,
                notification_id: recipient.notification_id,
                occurred_at: projection.occurred_at,
            })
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
    publish_resync_page(database, bus, accounts).await?;
    bus.drain(database, Duration::ZERO).await
}

async fn resync_page_in_job(
    context: &JobContext,
    bus: &dyn LiveBus,
    accounts: Vec<Uuid>,
) -> Result<bool> {
    context
        .step(publish_resync_page(context.database(), bus, accounts))
        .await?;
    let cutoff = Utc::now();
    drain_in_steps(bus, context, cutoff).await
}

async fn publish_resync_page(
    database: &Database,
    bus: &dyn LiveBus,
    accounts: Vec<Uuid>,
) -> Result<()> {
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
        })
}

const fn sorted_unique(labels: &[&str]) -> bool {
    let mut index = 1;
    while index < labels.len() {
        let left = labels[index - 1].as_bytes();
        let right = labels[index].as_bytes();
        let mut byte = 0;
        while byte < left.len() && byte < right.len() && left[byte] == right[byte] {
            byte += 1;
        }
        if byte == right.len() || (byte < left.len() && left[byte] > right[byte]) {
            return false;
        }
        index += 1;
    }
    true
}
