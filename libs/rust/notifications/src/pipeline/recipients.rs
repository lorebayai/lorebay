use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context, Result};
use jiff::tz::TimeZone;
use lorebay_core::{Event, FAN_OUT_PART, HandlerFailure};
use lorebay_database::Database;
use uuid::Uuid;

use crate::preferences::preferences_for_accounts;
use crate::repository::digest_setting::DigestSettingRows;
use crate::zone::read_time_zones;
use crate::{
    NotificationType, PipelineSettings, RecipientDirectory, RelayCopy, RowPlace, TypeRegistry,
    update_id,
};

use super::effects::{DeliveryEffects, Destination};
use super::projection::Projection;
use super::{PROFILE_CHANGE, PreparedUpdate, Recipient, Recipients};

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
    let mut by_event = HashMap::new();
    // Core reads continuations and parked replays on their own, with a fresh allowance.
    let mut budget = FAN_OUT_PART;
    for (event, notice, projection, delivery) in updates {
        let recipients =
            event_recipients(event, notice, delivery.addressed(), &accounts_by_tenant)?;
        // Core only stops the write on Part, which needs an advancing recipient cursor.
        let part_limit = budget.max(1);
        budget = budget.saturating_sub(recipients.len());
        lookups.add(event, notice, &recipients, &delivery);
        by_event.insert(
            event.id,
            PreparedUpdate {
                projection,
                delivery,
                recipients,
                part_limit,
            },
        );
    }

    let deleting = read_deleting(directory, lookups.accounts).await?;
    apply_namespaces(directory, &lookups.personal, &mut by_event, &deleting).await?;
    read_addresses(directory, registry, events, &mut by_event, &deleting).await?;
    let preferences = preferences_for_accounts(
        database.connection(),
        &lookups.preferences.into_iter().collect::<Vec<_>>(),
    )
    .await?;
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

type PreparedMoment<'a> = (&'a Event, &'a NotificationType, Projection, DeliveryEffects);

fn prepare_projection<'a>(
    registry: &'a TypeRegistry,
    settings: &PipelineSettings,
    event: &'a Event,
) -> Option<PreparedMoment<'a>> {
    let notice = registry.types_for(&event.kind, event.schema_version)?;
    if notice
        .surface
        .is_some_and(|surface| !(settings.released)(surface))
    {
        return None;
    }
    let delivery = DeliveryEffects::new(notice, &settings.notifier);
    if notice.update_kind.is_none() && delivery.pace.is_none() && !delivery.relay.enabled() {
        return None;
    }
    Some((
        event,
        notice,
        Projection::for_event(notice, event)?,
        delivery,
    ))
}

async fn tenant_accounts(
    directory: &dyn RecipientDirectory,
    updates: &[PreparedMoment<'_>],
    events: &[Event],
) -> Result<HashMap<Uuid, HashMap<Uuid, Uuid>>> {
    let mut requested = BTreeMap::<_, BTreeSet<_>>::new();
    for (event, _, _, delivery) in updates {
        if let Some(tenant_id) = event.tenant_id
            && !delivery.addressed()
            && !event.recipients.is_empty()
        {
            requested
                .entry(tenant_id)
                .or_default()
                .extend(event.recipients.iter().copied());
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
    notice: &NotificationType,
    addressed: bool,
    by_tenant: &HashMap<Uuid, HashMap<Uuid, Uuid>>,
) -> Result<Vec<Recipient>> {
    let type_key = notice.key.as_str();
    if addressed {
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
    let mut recipients: Vec<_> = event
        .recipients
        .iter()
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

fn recipient(event: &Event, type_key: &str, id: Uuid, person_id: Option<Uuid>) -> Recipient {
    Recipient {
        id,
        notification_id: update_id(event, id, type_key),
        tenant_id: event.tenant_id,
        person_id,
        personal: None,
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
        for recipient in &mut update.recipients {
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
        let Some(update) = updates
            .get_mut(&event.id)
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
        } else if event.kind == "account.email_changed"
            && update
                .recipients
                .iter()
                .any(|recipient| !deleting.contains(&recipient.id))
        {
            delivery.destination = Destination::Previous;
            delivery.address = directory.previous_address(event.id).await?;
        }
    }
    Ok(())
}

async fn read_deleting(
    directory: &dyn RecipientDirectory,
    accounts: BTreeSet<Uuid>,
) -> Result<HashSet<Uuid>> {
    if accounts.is_empty() {
        return Ok(HashSet::new());
    }
    directory
        .deleting(&accounts.into_iter().collect::<Vec<_>>())
        .await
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
