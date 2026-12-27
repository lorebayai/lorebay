use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;
use lorebay_core::HandlerFailure;
use sea_orm::{DatabaseTransaction, Set};
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::batching::{BatchIntent, BatchIntentKind, BatchMoment};
use crate::delivery::{
    ACCOUNT_RECIPIENT, BATCHED_PURPOSE, NOTICE_PURPOSE, PendingIntent, RECORD_RECIPIENT,
    REMINDER_PURPOSE, REQUEST_PURPOSE,
};
use crate::digest::local_day;
use crate::entity::{notification_delivery, notification_relay_item};
use crate::repository::notification_delivery::DeliveryRows;
use crate::repository::notification_relay_item::RelayItemRows;
use crate::{
    Category, Choice, EmailClass, EmailPace, EmailRule, EmailSettings, EventPolicy,
    NotificationClass, NotificationPreferences, NotificationType, PipelineSettings, RelayCopy,
    UpdateKind,
};

use super::{Kept, PreparedView, Recipient};

/// Where a notice's email goes; `DeliveryEffects::address` holds a read address.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Destination {
    /// The recipient account's current address, which the worker looks up when it sends.
    Account,
    /// The address the event replaced, which the read takes from the directory.
    Previous,
    /// The address the type's own reader finds in the event's record.
    Record,
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct DeliveryEffects {
    pub(super) destination: Destination,
    pub(super) address: Option<String>,
    pub(super) category: Option<Category>,
    pub(super) pace: Option<EmailPace>,
    pub(super) relay: RelayCopy,
    /// Whether this moment's policy is a security notice.
    pub(super) security: bool,
    class: EmailClass,
    /// `history.advanced.email_records`: how long an event's email record is kept.
    records_kept: Duration,
}

impl DeliveryEffects {
    pub(super) fn new(
        notice: &NotificationType,
        policy: &EventPolicy,
        settings: &PipelineSettings,
    ) -> Self {
        let notifier = &settings.notifier;
        let class = EmailClass::from(policy.class);
        let destination = if notice.address.is_some() {
            Destination::Record
        } else {
            Destination::Account
        };
        let (pace, category) = if notifier.offers_email(class) {
            match (&policy.email, policy.class) {
                (EmailRule::Always { pace, .. }, _) => (Some(*pace), None),
                (EmailRule::ByCategory { pace }, NotificationClass::Activity { category }) => {
                    (Some(*pace), category)
                }
                _ => (None, None),
            }
        } else {
            (None, None)
        };
        let relay = if destination == Destination::Account
            && notifier.offers_email(EmailClass::Transactional)
        {
            notice.relay_copy
        } else {
            RelayCopy::Off
        };
        Self {
            records_kept: settings.history.email_records,
            destination,
            address: None,
            category,
            pace: pace.filter(|pace| *pace != EmailPace::Gathered),
            relay,
            security: policy.class == NotificationClass::Security
                || policy.update_kind == Some(UpdateKind::Security),
            class,
        }
    }

    /// A record's own address, not an account's, receives the notice.
    pub(super) fn addressed(&self) -> bool {
        self.destination == Destination::Record
    }

    /// Refuses a notice for the replaced address when the read found none, so the current one never gets it.
    pub(super) fn check_previous(&self) -> Result<(), HandlerFailure> {
        if self.destination == Destination::Previous && self.address.is_none() {
            return Err(HandlerFailure {
                code: "missing_previous_address",
                step: Some("previous_address"),
            });
        }
        Ok(())
    }

    pub(super) fn writes_in_event_tenant(&self) -> bool {
        matches!(self.pace, Some(EmailPace::Batched | EmailPace::Reminder)) || self.relay.enabled()
    }

    fn eligible<'a>(
        &self,
        recipients: &'a [Recipient],
        preferences: &HashMap<Uuid, NotificationPreferences>,
    ) -> Vec<&'a Recipient> {
        recipients
            .iter()
            .filter(|recipient| self.opted_in(recipient.id, preferences))
            .collect()
    }

    /// Whether the account's choice for this notice's category leaves its email on.
    pub(super) fn opted_in(
        &self,
        account: Uuid,
        preferences: &HashMap<Uuid, NotificationPreferences>,
    ) -> bool {
        self.category.is_none_or(|category| {
            preferences
                .get(&account)
                .map_or(Choice::On, |choices| choices.choice(category))
                == Choice::On
        })
    }

    fn intent<'a>(
        &'a self,
        update: &'a PreparedView,
        recipient: &Recipient,
        purpose: &'a str,
    ) -> PendingIntent<'a> {
        let (tenant_id, person_id) = if purpose == NOTICE_PURPOSE {
            recipient.inbox_scope()
        } else {
            (recipient.tenant_id, recipient.person_id)
        };
        PendingIntent {
            recipient_id: recipient.id,
            tenant_id,
            person_id,
            recipient_kind: if self.addressed() {
                RECORD_RECIPIENT
            } else {
                ACCOUNT_RECIPIENT
            },
            address: self.address.as_deref(),
            type_key: &update.projection.type_key,
            class: self.class,
            purpose,
            due_at: update.projection.occurred_at,
        }
    }
}

pub(super) async fn write_deliveries(
    transaction: &DatabaseTransaction,
    update: &PreparedView,
    kept: &Kept,
    (preferences, identical): (&HashMap<Uuid, NotificationPreferences>, &HashSet<Uuid>),
    (now, emails): (DateTime<Utc>, &EmailSettings),
) -> Result<()> {
    let delivery = &update.delivery;
    let Some(pace) = delivery.pace else {
        return Ok(());
    };
    if delivery.addressed() && delivery.address.is_none() {
        return Ok(());
    }
    if !kept.inbox.is_empty() {
        delivery.check_previous()?;
    }
    // A notice intent sits in the Inbox's scope, a batched or reminder one in the event's tenant.
    let rows = match pace {
        EmailPace::AtOnce => delivery
            .eligible(&kept.inbox, preferences)
            .into_iter()
            .map(|recipient| event_intent(update, recipient, NOTICE_PURPOSE, emails, now))
            .collect(),
        EmailPace::Batched => {
            let recipients: Vec<_> = delivery
                .eligible(&kept.event_tenant, preferences)
                .into_iter()
                .filter(|recipient| {
                    recipient
                        .person_id
                        .is_none_or(|person| !identical.contains(&person))
                })
                .collect();
            batch_intents(transaction, update, &recipients, emails, now).await?
        }
        EmailPace::Gathered => return Ok(()),
        EmailPace::Reminder => delivery
            .eligible(&kept.event_tenant, preferences)
            .into_iter()
            .map(|recipient| event_intent(update, recipient, REMINDER_PURPOSE, emails, now))
            .collect(),
    };
    DeliveryRows::new(transaction).insert_many(&rows).await?;
    Ok(())
}

pub(super) async fn write_relay_items<'a>(
    transaction: &DatabaseTransaction,
    update: &PreparedView,
    recipients: impl Iterator<Item = &'a Recipient> + 'a,
    zones: &HashMap<Uuid, TimeZone>,
) -> Result<()> {
    let people: Vec<_> = update.relay_people(recipients).collect();
    let Some(&(_, tenant, _)) = people.first() else {
        return Ok(());
    };
    let held = if update.delivery.relay == RelayCopy::QuestionAnswer {
        held_answers(
            transaction,
            people.iter().map(|(recipient, _, _)| recipient.id),
            tenant,
            update.projection.occurred_at,
            zones,
        )
        .await?
    } else {
        HashSet::new()
    };
    let rows = people
        .into_iter()
        .map(
            |(recipient, tenant, person)| notification_relay_item::ActiveModel {
                id: Set(Uuid::now_v7()),
                person_id: Set(person),
                tenant_id: Set(tenant),
                account_id: Set(recipient.id),
                event_id: Set(update.projection.event_id),
                record_id: Set(update.projection.record_id),
                decided_at: Set(update.projection.occurred_at.fixed_offset()),
                held: Set(held.contains(&recipient.id)),
                delivery_id: Set(None),
                kept_until: Set(None),
            },
        )
        .collect();
    RelayItemRows::new(transaction).insert_many(rows).await?;
    Ok(())
}

impl PreparedView {
    pub(super) fn relay_people<'a>(
        &self,
        recipients: impl Iterator<Item = &'a Recipient> + 'a,
    ) -> impl Iterator<Item = (&'a Recipient, Uuid, Uuid)> + 'a {
        let enabled = self.delivery.relay.enabled();
        recipients
            .filter(move |_| enabled)
            .filter_map(|recipient| Some((recipient, recipient.tenant_id?, recipient.person_id?)))
    }
}

async fn held_answers(
    transaction: &DatabaseTransaction,
    accounts: impl Iterator<Item = Uuid>,
    tenant: Uuid,
    at: DateTime<Utc>,
    zones: &HashMap<Uuid, TimeZone>,
) -> Result<HashSet<Uuid>> {
    let mut bounds = HashMap::new();
    let (mut first, mut last) = (at, at);
    for account in accounts {
        let zone = zones
            .get(&account)
            .context("missing prepared relay time zone")?;
        let day = local_day(at, zone)?;
        for span in &day.ranges {
            first = first.min(span.start);
            last = last.max(span.end);
        }
        bounds.insert(account, day.ranges);
    }
    let accounts: Vec<_> = bounds.keys().copied().collect();
    let copies = RelayItemRows::new(transaction)
        .copied_decisions_between(&accounts, tenant, first.fixed_offset(), last.fixed_offset())
        .await?;
    Ok(copies
        .into_iter()
        .filter_map(|(account, decided_at)| {
            let ranges = bounds.get(&account)?;
            ranges
                .iter()
                .any(|span| span.contains(&decided_at.to_utc()))
                .then_some(account)
        })
        .collect())
}

fn event_intent(
    update: &PreparedView,
    recipient: &Recipient,
    purpose: &str,
    emails: &EmailSettings,
    now: DateTime<Utc>,
) -> notification_delivery::ActiveModel {
    let projection = &update.projection;
    let mut row = update
        .delivery
        .intent(update, recipient, purpose)
        .for_event(
            (
                projection.event_id,
                &projection.event_kind,
                projection.schema_version,
            ),
            projection.fields.clone(),
            emails,
            (now, update.delivery.records_kept),
        );
    row.object_refs = Set(Some(projection.object_refs.clone()));
    row.space_id = Set(projection.space_id);
    row.record_id = Set(projection.record_id);
    row.outermost_id = Set(projection.outermost_id);
    row.agent_id = Set(projection.agent_id);
    row
}

async fn batch_intents(
    transaction: &DatabaseTransaction,
    update: &PreparedView,
    recipients: &[&Recipient],
    emails: &EmailSettings,
    now: DateTime<Utc>,
) -> Result<Vec<notification_delivery::ActiveModel>> {
    let projection = &update.projection;
    let (Some(agent), Some(tenant)) = (
        projection.agent_id,
        recipients
            .first()
            .and_then(|recipient| recipient.person_id.and(recipient.tenant_id)),
    ) else {
        if projection.occurred_at + emails.give_up_after() <= now {
            return Ok(Vec::new());
        }
        // A shared window needs a person, tenant, and agent.
        return Ok(recipients
            .iter()
            .map(|recipient| event_intent(update, recipient, REQUEST_PURPOSE, emails, now))
            .collect());
    };
    let by_person = recipients
        .iter()
        .filter_map(|recipient| Some((recipient.person_id?, recipient.id)))
        .collect();
    let batch = BatchMoment {
        event: projection.event_id,
        tenant,
        agent,
        occurred_at: projection.occurred_at,
        recipients: &by_person,
        emails: *emails,
    };
    let mut admitted: BTreeMap<_, _> = batch.admit(transaction, now).await?;
    Ok(recipients
        .iter()
        .filter_map(|recipient| {
            let person = recipient.person_id?;
            Some(batch_intent(
                update,
                recipient,
                admitted.remove(&person)?,
                &batch,
                now,
            ))
        })
        .collect())
}

fn batch_intent(
    update: &PreparedView,
    recipient: &Recipient,
    intent: BatchIntent,
    batch: &BatchMoment<'_>,
    now: DateTime<Utc>,
) -> notification_delivery::ActiveModel {
    let mut row = match intent.kind {
        BatchIntentKind::Request => {
            event_intent(update, recipient, REQUEST_PURPOSE, &batch.emails, now)
        }
        BatchIntentKind::Summary => {
            let at = intent.start.timestamp_micros();
            let person = recipient.person_id.unwrap_or(recipient.id);
            let key = format!("batch:{}:{person}:{}:{at}", batch.tenant, batch.agent);
            update
                .delivery
                .intent(update, recipient, BATCHED_PURPOSE)
                .for_slot(key, intent.start, &batch.emails, now)
        }
    };
    row.batch_started_at = Set(Some(intent.start.fixed_offset()));
    row.agent_id = Set(Some(batch.agent));
    row
}
