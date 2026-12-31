use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use jiff::tz::TimeZone;
use lorebay_auth::EMAIL_HAD_PREVIOUS_ADDRESS;
use lorebay_core::{ActorKind, Event, HandlerFailure};
use lorebay_database::Database;
use serde_json::Value;
use uuid::Uuid;

use crate::erasure::{RowScopes, deleted_scopes};
use crate::preferences::preferences_for_accounts;
use crate::repository::digest_setting::DigestSettingRows;
use crate::repository::notification_delivery::DeliveryRows;
use crate::types::{
    ANSWER_NOT_SENT_KEY, DECISIONS_ANSWERED_TYPE_KEY, DECISIONS_RECORDED_TYPE_KEY,
    SPACES_FORMER_OWNER_RETURNED, SPACES_GOALS_RECEIVED, SPACES_REMOVED, SPACES_REQUESTS_RECEIVED,
    WAITING_KEY, is_owner_succession, is_question, is_waiting_question,
};
use crate::zone::read_time_zones;
use crate::{
    EmailPace, EmailSettings, IdenticalAsk, NotificationPreferences, NotificationType,
    PipelineSettings, RecipientDirectory, RelayCopy, RowPlace, TypeRegistry, update_id,
};

use super::effects::{DeliveryEffects, Destination};
use super::projection::Projection;
use super::{PROFILE_CHANGE, PreparedUpdate, PreparedView, Recipient, Recipients, View};

pub(super) async fn prepare(
    database: &Database,
    registry: &TypeRegistry,
    settings: &PipelineSettings,
    events: &[Event],
) -> Result<Recipients> {
    let updates: Vec<_> = events
        .iter()
        .filter_map(|event| prepare_projection(registry, settings, event))
        .collect();
    let directory = &*settings.directory;
    let accounts_by_tenant = tenant_accounts(directory, &updates, events).await?;
    let profiles = profile_accounts(events, &accounts_by_tenant);
    let mut lookups = RecipientLookups::new(database, profiles.values().copied()).await?;
    let mut by_event = prepare_updates(
        updates,
        registry,
        &mut lookups,
        &accounts_by_tenant,
        settings.emails.fan_out,
    )?;

    let deleting = read_deleting(database, directory, lookups.accounts).await?;
    apply_namespaces(directory, &lookups.personal, &mut by_event, &deleting).await?;
    read_addresses(directory, registry, events, &mut by_event, &deleting).await?;
    let preferences = preferences_for_accounts(
        database.connection(),
        &lookups.preferences.into_iter().collect::<Vec<_>>(),
    )
    .await?;
    let skipped = Skipped {
        deleting: &deleting,
        preferences: &preferences,
        now: DateTime::from(settings.clock.now()),
        emails: settings.emails,
    };
    mark_identical(settings, database, events, &mut by_event, &skipped).await?;
    let zones = read_zones(directory, lookups.zones, &deleting).await?;
    let profiles = profiles
        .into_iter()
        .filter(|(_, account)| !deleting.contains(account))
        .collect();
    Ok(Recipients {
        order: events.iter().map(|event| event.id).collect(),
        by_event,
        deleting,
        profiles,
        preferences,
        zones,
    })
}

fn prepare_updates(
    updates: Vec<PreparedMoment<'_>>,
    registry: &TypeRegistry,
    lookups: &mut RecipientLookups,
    accounts: &HashMap<Uuid, HashMap<Uuid, Uuid>>,
    fan_out: usize,
) -> Result<HashMap<Uuid, PreparedUpdate>> {
    let mut by_event = HashMap::new();
    // Core reads continuations and parked replays on their own, with a fresh allowance.
    let mut budget = fan_out;
    for (event, mut update) in updates {
        let recipients = event_recipients(event, registry, &update, accounts)?;
        // Core only stops the write on Part, which needs an advancing recipient cursor.
        let part_limit = budget.max(1);
        budget = budget.saturating_sub(recipients.len());
        for view in update.views() {
            let notice = registry
                .get(&view.projection.type_key)
                .context("missing prepared type")?;
            let own: Vec<_> = recipients
                .iter()
                .filter(|recipient| {
                    update
                        .view(recipient)
                        .is_some_and(|own| own.projection.type_key == view.projection.type_key)
                })
                .copied()
                .collect();
            lookups.add(event, notice, &own, &view.delivery);
        }
        update.recipients = recipients;
        update.part_limit = part_limit;
        by_event.insert(event.id, update);
    }

    Ok(by_event)
}

struct RecipientLookups {
    accounts: BTreeSet<Uuid>,
    personal: BTreeMap<Uuid, Vec<Uuid>>,
    preferences: BTreeSet<Uuid>,
    zones: BTreeSet<Uuid>,
}

impl RecipientLookups {
    async fn new(
        database: &Database,
        profile_accounts: impl Iterator<Item = Uuid>,
    ) -> Result<Self> {
        let accounts: BTreeSet<_> = profile_accounts.collect();
        let zones = DigestSettingRows::new(database.connection())
            .enabled_accounts(&accounts.iter().copied().collect::<Vec<_>>())
            .await?
            .into_iter()
            .collect();
        Ok(Self {
            accounts,
            personal: BTreeMap::new(),
            preferences: BTreeSet::new(),
            zones,
        })
    }

    fn add(
        &mut self,
        event: &Event,
        notice: &NotificationType,
        recipients: &[Recipient],
        delivery: &DeliveryEffects,
    ) {
        if delivery.addressed() {
            return;
        }
        let accounts = recipients.iter().map(|recipient| recipient.id);
        self.accounts.extend(accounts.clone());
        if delivery.category.is_some() {
            self.preferences.extend(accounts.clone());
        }
        if delivery.relay == RelayCopy::QuestionAnswer && event.tenant_id.is_some() {
            self.zones.extend(accounts.clone());
        }
        if event.tenant_id.is_some() && notice.row == RowPlace::PersonalNamespace {
            self.personal.insert(event.id, accounts.collect());
        }
    }
}

type PreparedMoment<'a> = (&'a Event, PreparedUpdate);

fn prepare_projection<'a>(
    registry: &TypeRegistry,
    settings: &PipelineSettings,
    event: &'a Event,
) -> Option<PreparedMoment<'a>> {
    let primary = registry
        .types_for(&event.kind, event.schema_version)
        .and_then(|notice| prepare_view(notice, settings, event));
    let relayed = recorded_for(event).and_then(|person| {
        let key = if event.kind == "request.resolved"
            && event.operation == "AnswerRequest"
            && event.metadata.get("kind").and_then(Value::as_str) == Some("question")
        {
            DECISIONS_ANSWERED_TYPE_KEY
        } else {
            DECISIONS_RECORDED_TYPE_KEY
        };
        let notice = registry.get(key)?;
        Some((prepare_view(notice, settings, event)?, person))
    });
    if primary.is_none() && relayed.is_none() {
        return None;
    }
    Some((
        event,
        PreparedUpdate {
            primary,
            relayed,
            recipients: Vec::new(),
            part_limit: 0,
            identical: HashSet::new(),
        },
    ))
}

fn prepare_view(
    notice: &NotificationType,
    settings: &PipelineSettings,
    event: &Event,
) -> Option<PreparedView> {
    if notice
        .surface
        .is_some_and(|surface| !(settings.released)(surface))
    {
        return None;
    }
    let (projection, policy) = Projection::for_event(notice, event)?;
    let delivery = DeliveryEffects::new(notice, &policy, settings);
    if policy.update_kind.is_none() && delivery.pace.is_none() && !delivery.relay.enabled() {
        return None;
    }
    Some(PreparedView {
        projection,
        delivery,
    })
}

fn recorded_for(event: &Event) -> Option<Uuid> {
    event.metadata.get("recorded_for")?.as_str()?.parse().ok()
}

async fn tenant_accounts(
    directory: &dyn RecipientDirectory,
    updates: &[PreparedMoment<'_>],
    events: &[Event],
) -> Result<HashMap<Uuid, HashMap<Uuid, Uuid>>> {
    let mut requested = BTreeMap::<_, BTreeSet<_>>::new();
    for (event, update) in updates {
        if let Some(tenant_id) = event.tenant_id
            && update.views().any(|view| !view.delivery.addressed())
            && (!event.recipients.is_empty() || update.relayed.is_some())
        {
            requested.entry(tenant_id).or_default().extend(
                event
                    .recipients
                    .iter()
                    .copied()
                    .chain(update.relayed.as_ref().map(|(_, person)| *person)),
            );
        }
    }
    for (tenant, person) in events.iter().filter_map(profile_person) {
        requested.entry(tenant).or_default().insert(person);
    }
    let mut by_tenant = HashMap::new();
    for (tenant_id, person_ids) in requested {
        let person_ids: Vec<_> = person_ids.into_iter().collect();
        by_tenant.insert(tenant_id, directory.accounts(tenant_id, &person_ids).await?);
    }
    Ok(by_tenant)
}

fn profile_person(event: &Event) -> Option<(Uuid, Uuid)> {
    if event.kind == PROFILE_CHANGE && event.schema_version == 1 {
        let record = event
            .refs
            .record
            .as_ref()
            .filter(|record| record.kind == "person")?;
        Some((event.tenant_id?, record.id))
    } else {
        None
    }
}

fn profile_accounts(
    events: &[Event],
    by_tenant: &HashMap<Uuid, HashMap<Uuid, Uuid>>,
) -> HashMap<Uuid, Uuid> {
    events
        .iter()
        .filter_map(|event| {
            let (tenant, person) = profile_person(event)?;
            Some((event.id, *by_tenant.get(&tenant)?.get(&person)?))
        })
        .collect()
}

fn event_recipients(
    event: &Event,
    registry: &TypeRegistry,
    update: &PreparedUpdate,
    by_tenant: &HashMap<Uuid, HashMap<Uuid, Uuid>>,
) -> Result<Vec<Recipient>> {
    let mut recipients = if let Some(view) = &update.primary {
        let notice = registry
            .get(&view.projection.type_key)
            .context("missing primary type")?;
        primary_recipients(event, notice, &view.delivery, by_tenant)?
    } else {
        Vec::new()
    };
    if let Some((view, person)) = &update.relayed {
        recipients.retain(|recipient| recipient.person_id != Some(*person));
        if let Some(account) = event
            .tenant_id
            .and_then(|tenant| by_tenant.get(&tenant))
            .and_then(|accounts| accounts.get(person))
        {
            let mut relayed = recipient(event, &view.projection.type_key, *account, Some(*person));
            relayed.view = View::Relayed;
            recipients.push(relayed);
        }
    }
    recipients.sort_unstable_by_key(|recipient| (recipient.id, recipient.person_id));
    recipients.dedup_by_key(|recipient| recipient.id);
    Ok(recipients)
}

fn primary_recipients(
    event: &Event,
    notice: &NotificationType,
    delivery: &DeliveryEffects,
    by_tenant: &HashMap<Uuid, HashMap<Uuid, Uuid>>,
) -> Result<Vec<Recipient>> {
    let type_key = notice.key.as_str();
    if delivery.addressed() {
        let record = event.refs.record.as_ref().ok_or(HandlerFailure {
            code: "missing_address_record",
            step: Some("address"),
        })?;
        return Ok(vec![recipient(event, type_key, record.id, None)]);
    }
    let Some(tenant_id) = event.tenant_id else {
        return Ok(event
            .account_id
            .into_iter()
            .map(|account_id| recipient(event, type_key, account_id, None))
            .collect());
    };
    let Some(accounts) = by_tenant.get(&tenant_id) else {
        return Ok(Vec::new());
    };
    let narrowed = notice.handler.recipients(event);
    let own_action = own_action_of(event, notice, delivery.security);
    let mut recipients: Vec<_> = event
        .recipients
        .iter()
        .filter(|person_id| Some(**person_id) != own_action)
        .filter(|person_id| {
            narrowed
                .as_ref()
                .is_none_or(|only| only.contains(person_id))
        })
        .filter_map(|person_id| {
            let account_id = *accounts.get(person_id)?;
            Some(recipient(event, type_key, account_id, Some(*person_id)))
        })
        .collect();
    recipients.sort_unstable_by_key(|recipient| (recipient.id, recipient.person_id));
    recipients.dedup_by_key(|recipient| recipient.id);
    Ok(recipients)
}

/// Identifies the actor when the Inbox suppresses their own update. Security notices, new waiting
/// requests, unsent answers and automatic changes of ownership still reach them.
fn own_action_of(event: &Event, notice: &NotificationType, security: bool) -> Option<Uuid> {
    let org_departure_transfer = matches!(
        notice.key.as_str(),
        SPACES_GOALS_RECEIVED | SPACES_REQUESTS_RECEIVED | SPACES_REMOVED
    ) && matches!(
        event.metadata.get("cause").and_then(Value::as_str),
        Some("person_left" | "person_removed")
    );
    let still_told = security
        || matches!(
            notice.key.as_str(),
            WAITING_KEY | ANSWER_NOT_SENT_KEY | SPACES_FORMER_OWNER_RETURNED
        )
        || is_owner_succession(event)
        || org_departure_transfer;
    event
        .actor
        .as_ref()
        .filter(|actor| actor.kind == ActorKind::Person && !still_told)
        .map(|actor| actor.person_id)
}

fn recipient(event: &Event, type_key: &str, id: Uuid, person_id: Option<Uuid>) -> Recipient {
    Recipient {
        id,
        notification_id: update_id(event, id, type_key),
        tenant_id: event.tenant_id,
        person_id,
        personal: None,
        view: View::Primary,
    }
}

async fn apply_namespaces(
    directory: &dyn RecipientDirectory,
    personal: &BTreeMap<Uuid, Vec<Uuid>>,
    updates: &mut HashMap<Uuid, PreparedUpdate>,
    deleting: &HashSet<Uuid>,
) -> Result<()> {
    let accounts: Vec<_> = personal
        .values()
        .flatten()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if accounts.is_empty() {
        return Ok(());
    }
    let namespaces = directory.personal_namespaces(&accounts).await?;
    for event_id in personal.keys() {
        let update = updates
            .get_mut(event_id)
            .context("missing prepared Personal update")?;
        for recipient in update
            .recipients
            .iter_mut()
            .filter(|recipient| recipient.view == View::Primary)
        {
            recipient.personal = namespaces.get(&recipient.id).copied();
            if recipient.personal.is_none() && !deleting.contains(&recipient.id) {
                return Err(HandlerFailure {
                    code: "missing_personal_namespace",
                    step: None,
                }
                .into());
            }
        }
    }
    Ok(())
}

async fn read_addresses(
    directory: &dyn RecipientDirectory,
    registry: &TypeRegistry,
    events: &[Event],
    updates: &mut HashMap<Uuid, PreparedUpdate>,
    deleting: &HashSet<Uuid>,
) -> Result<()> {
    for event in events {
        if let Some(update) = updates.get_mut(&event.id)
            && let Some(view) = &mut update.primary
        {
            classify_destination(event, view, &update.recipients, deleting);
        }
    }
    let ids = updates
        .iter()
        .filter(|(_, update)| {
            update
                .primary
                .as_ref()
                .is_some_and(|view| view.delivery.destination == Destination::Previous)
        })
        .map(|(id, _)| *id)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>();
    let previous = if ids.is_empty() {
        HashMap::new()
    } else {
        directory.previous_addresses(&ids).await?
    };
    for event in events {
        let Some(update) = updates
            .get_mut(&event.id)
            .and_then(|update| update.primary.as_mut())
            .filter(|update| update.delivery.pace.is_some())
        else {
            continue;
        };
        let delivery = &mut update.delivery;
        if delivery.addressed() {
            let address = registry
                .get(&update.projection.type_key)
                .and_then(|notice| notice.address.as_ref())
                .context("missing addressed notification reader")?;
            delivery.address = address.address(event).await?;
        } else if delivery.destination == Destination::Previous {
            delivery.address = previous.get(&event.id).cloned().flatten();
        }
    }
    Ok(())
}

fn classify_destination(
    event: &Event,
    update: &mut PreparedView,
    recipients: &[Recipient],
    deleting: &HashSet<Uuid>,
) {
    if event.kind != EMAIL_CHANGED
        || update.delivery.pace.is_none()
        || update.delivery.addressed()
        || recipients
            .iter()
            .all(|recipient| deleting.contains(&recipient.id))
    {
        return;
    }
    if event.metadata.get(EMAIL_HAD_PREVIOUS_ADDRESS) == Some(&Value::Bool(false)) {
        update.delivery.pace = None;
        update.delivery.relay = RelayCopy::Off;
    } else {
        update.delivery.destination = Destination::Previous;
    }
}

const EMAIL_CHANGED: &str = "account.email_changed";

#[derive(Clone, Copy, Debug)]
struct Question {
    event_id: Uuid,
    request_id: Uuid,
    tenant_id: Uuid,
    person_id: Uuid,
    account_id: Uuid,
}

/// What leaves a recipient out of the identical-question check: a deleting account,
/// an off Waiting on you choice or an expired question.
struct Skipped<'a> {
    deleting: &'a HashSet<Uuid>,
    preferences: &'a HashMap<Uuid, NotificationPreferences>,
    now: DateTime<Utc>,
    emails: EmailSettings,
}

async fn mark_identical(
    settings: &PipelineSettings,
    database: &Database,
    events: &[Event],
    updates: &mut HashMap<Uuid, PreparedUpdate>,
    skipped: &Skipped<'_>,
) -> Result<()> {
    let questions = batched_questions(events, updates, skipped);
    if questions.is_empty() {
        return Ok(());
    }
    let asks = identical_asks(database, &questions, skipped.now).await?;
    if asks.is_empty() {
        return Ok(());
    }
    let identical = settings.directory.identical_questions(&asks).await?;
    for question in questions {
        if identical.contains(&(question.request_id, question.person_id))
            && let Some(update) = updates.get_mut(&question.event_id)
        {
            update.identical.insert(question.person_id);
        }
    }
    Ok(())
}

fn batched_questions(
    events: &[Event],
    updates: &HashMap<Uuid, PreparedUpdate>,
    skipped: &Skipped<'_>,
) -> Vec<Question> {
    events
        .iter()
        .filter_map(|event| {
            let update = updates.get(&event.id)?;
            Some((event, update, update.primary.as_ref()?))
        })
        .filter(|(_, _, update)| {
            update.delivery.pace == Some(EmailPace::Batched)
                && is_waiting_question(&update.projection.type_key, &update.projection.fields)
                && update.projection.occurred_at + skipped.emails.give_up_after() > skipped.now
        })
        .flat_map(|(event, prepared, update)| {
            let request_id = update.projection.record_id;
            let recipients = prepared.recipients.iter().filter(|recipient| {
                recipient.view == View::Primary
                    && !skipped.deleting.contains(&recipient.id)
                    && update.delivery.opted_in(recipient.id, skipped.preferences)
            });
            recipients.filter_map(move |recipient| {
                Some(Question {
                    event_id: event.id,
                    request_id: request_id?,
                    tenant_id: event.tenant_id?,
                    person_id: recipient.person_id?,
                    account_id: recipient.id,
                })
            })
        })
        .collect()
}

async fn identical_asks(
    database: &Database,
    questions: &[Question],
    now: DateTime<Utc>,
) -> Result<Vec<IdenticalAsk>> {
    let mut accounts = BTreeMap::<Uuid, BTreeSet<Uuid>>::new();
    for question in questions {
        accounts
            .entry(question.tenant_id)
            .or_default()
            .insert(question.account_id);
    }
    // One read per tenant covers every person asked about in it.
    let rows = DeliveryRows::new(database.connection());
    let mut stored = HashMap::<(Uuid, Uuid), Vec<Uuid>>::new();
    for (tenant, accounts) in accounts {
        let accounts: Vec<_> = accounts.into_iter().collect();
        for (account, request, fields) in rows
            .pending_or_sent_request_intents(&accounts, tenant, WAITING_KEY, now.fixed_offset())
            .await?
        {
            if is_question(&fields) {
                stored.entry((account, tenant)).or_default().push(request);
            }
        }
    }
    let mut batched = HashMap::<(Uuid, Uuid), Vec<Uuid>>::new();
    let mut asks = Vec::new();
    for question in questions {
        let key = (question.account_id, question.tenant_id);
        let mut earlier = stored.get(&key).cloned().unwrap_or_default();
        let before = batched.entry(key).or_default();
        earlier.extend(before.iter().copied());
        before.push(question.request_id);
        let mut seen = HashSet::from([question.request_id]);
        earlier.retain(|id| seen.insert(*id));
        if !earlier.is_empty() {
            asks.push(
                IdenticalAsk::builder()
                    .request_id(question.request_id)
                    .person_id(question.person_id)
                    .tenant_id(question.tenant_id)
                    .earlier(earlier)
                    .build(),
            );
        }
    }
    Ok(asks)
}

async fn read_deleting(
    database: &Database,
    directory: &dyn RecipientDirectory,
    accounts: BTreeSet<Uuid>,
) -> Result<HashSet<Uuid>> {
    if accounts.is_empty() {
        return Ok(HashSet::new());
    }
    let scopes = accounts
        .iter()
        .map(|id| RowScopes {
            account_id: Some(*id),
            ..RowScopes::default()
        })
        .collect::<Vec<_>>();
    let mut deleting = deleted_scopes(database.connection(), &scopes)
        .await?
        .into_iter()
        .map(|scope| scope.id)
        .collect::<HashSet<_>>();
    let live = accounts
        .into_iter()
        .filter(|id| !deleting.contains(id))
        .collect::<Vec<_>>();
    if !live.is_empty() {
        deleting.extend(directory.deleting(&live).await?);
    }
    Ok(deleting)
}

async fn read_zones(
    directory: &dyn RecipientDirectory,
    accounts: BTreeSet<Uuid>,
    deleting: &HashSet<Uuid>,
) -> Result<HashMap<Uuid, TimeZone>> {
    let accounts: Vec<_> = accounts
        .into_iter()
        .filter(|account| !deleting.contains(account))
        .collect();
    read_time_zones(directory, &accounts).await
}
