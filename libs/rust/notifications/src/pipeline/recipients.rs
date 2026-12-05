use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use anyhow::{Context, Result};
use lorebay_core::{Event, FAN_OUT_PART, HandlerFailure};
use uuid::Uuid;

use crate::{
    NotificationType, PipelineSettings, RecipientDirectory, RowPlace, TypeRegistry, update_id,
};

use super::projection::Projection;
use super::{PreparedUpdate, Recipient, Recipients};

pub(super) async fn prepare(
    registry: &TypeRegistry,
    settings: &PipelineSettings,
    events: &[Event],
) -> Result<Recipients> {
    let updates: Vec<_> = events
        .iter()
        .filter_map(|event| prepare_projection(registry, settings, event))
        .collect();
    let directory = &*settings.directory;
    let accounts_by_tenant = tenant_accounts(directory, &updates).await?;
    let mut by_event = HashMap::new();
    let mut all_accounts = BTreeSet::new();
    let mut personal_accounts = BTreeSet::new();
    let mut personal_events = Vec::new();
    // Core reads continuations and parked replays on their own, with a fresh allowance.
    let mut budget = FAN_OUT_PART;
    for (event, notice, projection) in updates {
        let recipients = event_recipients(event, &projection.type_key, &accounts_by_tenant);
        // Core only stops the write on Part, which needs an advancing recipient cursor.
        let part_limit = budget.max(1);
        budget = budget.saturating_sub(recipients.len());
        all_accounts.extend(recipients.iter().map(|recipient| recipient.account_id));
        if event.tenant_id.is_some() && notice.row == RowPlace::PersonalNamespace {
            personal_accounts.extend(recipients.iter().map(|recipient| recipient.account_id));
            personal_events.push(event.id);
        }
        by_event.insert(
            event.id,
            PreparedUpdate {
                projection,
                recipients,
                part_limit,
            },
        );
    }

    let namespaces = if personal_accounts.is_empty() {
        HashMap::new()
    } else {
        directory
            .personal_namespaces(&personal_accounts.into_iter().collect::<Vec<_>>())
            .await?
    };
    let deleting = if all_accounts.is_empty() {
        HashSet::new()
    } else {
        directory
            .deleting(&all_accounts.into_iter().collect::<Vec<_>>())
            .await?
    };
    for event_id in personal_events {
        let update = by_event
            .get_mut(&event_id)
            .context("missing prepared Personal update")?;
        place_in_personal(&mut update.recipients, &namespaces, &deleting)?;
    }
    Ok(Recipients {
        order: events.iter().map(|event| event.id).collect(),
        by_event,
        deleting,
    })
}

fn prepare_projection<'a>(
    registry: &'a TypeRegistry,
    settings: &PipelineSettings,
    event: &'a Event,
) -> Option<(&'a Event, &'a NotificationType, Projection)> {
    let notice = registry.types_for(&event.kind, event.schema_version)?;
    if notice
        .surface
        .is_some_and(|surface| !(settings.released)(surface))
    {
        return None;
    }
    Some((event, notice, Projection::for_event(notice, event)?))
}

async fn tenant_accounts(
    directory: &dyn RecipientDirectory,
    updates: &[(&Event, &NotificationType, Projection)],
) -> Result<HashMap<Uuid, HashMap<Uuid, Uuid>>> {
    let mut requested = BTreeMap::<_, BTreeSet<_>>::new();
    for (event, _, _) in updates {
        if let Some(tenant_id) = event.tenant_id
            && !event.recipients.is_empty()
        {
            requested
                .entry(tenant_id)
                .or_default()
                .extend(event.recipients.iter().copied());
        }
    }
    let mut by_tenant = HashMap::new();
    for (tenant_id, person_ids) in requested {
        let person_ids: Vec<_> = person_ids.into_iter().collect();
        by_tenant.insert(tenant_id, directory.accounts(tenant_id, &person_ids).await?);
    }
    Ok(by_tenant)
}

fn event_recipients(
    event: &Event,
    type_key: &str,
    by_tenant: &HashMap<Uuid, HashMap<Uuid, Uuid>>,
) -> Vec<Recipient> {
    let Some(tenant_id) = event.tenant_id else {
        return event
            .account_id
            .into_iter()
            .map(|account_id| Recipient {
                account_id,
                notification_id: update_id(event, account_id, type_key),
                tenant_id: None,
                person_id: None,
            })
            .collect();
    };
    let Some(accounts) = by_tenant.get(&tenant_id) else {
        return Vec::new();
    };
    let mut recipients: Vec<_> = event
        .recipients
        .iter()
        .filter_map(|person_id| {
            let account_id = *accounts.get(person_id)?;
            Some(Recipient {
                account_id,
                notification_id: update_id(event, account_id, type_key),
                tenant_id: Some(tenant_id),
                person_id: Some(*person_id),
            })
        })
        .collect();
    recipients.sort_unstable_by_key(|recipient| (recipient.account_id, recipient.person_id));
    recipients.dedup_by_key(|recipient| recipient.account_id);
    recipients
}

fn place_in_personal(
    recipients: &mut [Recipient],
    namespaces: &HashMap<Uuid, (Uuid, Uuid)>,
    deleting: &HashSet<Uuid>,
) -> Result<()> {
    for recipient in recipients {
        if let Some(&(tenant_id, person_id)) = namespaces.get(&recipient.account_id) {
            recipient.tenant_id = Some(tenant_id);
            recipient.person_id = Some(person_id);
        } else if deleting.contains(&recipient.account_id) {
            recipient.tenant_id = None;
            recipient.person_id = None;
        } else {
            return Err(HandlerFailure {
                code: "missing_personal_namespace",
                step: None,
            }
            .into());
        }
    }
    Ok(())
}
