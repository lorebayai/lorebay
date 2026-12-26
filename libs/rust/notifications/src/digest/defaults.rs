use std::collections::{BTreeSet, HashSet};
use std::sync::Arc;

use anyhow::Result as AnyResult;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_auth::{account_ids_page_in, deleting_accounts_in, lock_live_accounts_key_share_in};
use lorebay_core::{
    CREATOR_ACCOUNT_ID, ChangeConsumer, Event, LogHandler, TENANT_CREATED, TENANT_KIND,
};
use lorebay_database::{Database, WriteError};
use lorebay_types::Clock;
use sea_orm::{ActiveEnum as _, DatabaseTransaction, DbErr, Set};
use serde_json::{Value, from_value};
use uuid::Uuid;

use super::{DigestProgress, DigestSchedule};
use crate::entity::digest_setting::ActiveModel;
use crate::erasure::{RowScopes, deleted_scopes, is_deleted};
use crate::repository::digest_setting::DigestSettingRows;
use crate::repository::notification_delivery::DeliveryRows;
use crate::{DigestFrequency, EmailSettings};

/// Ensures missing digest defaults exist for eligible live accounts in `tx`, returning inserted row count.
pub async fn ensure_digest_settings_in(
    tx: &DatabaseTransaction,
    account_ids: &[Uuid],
    clock: &dyn Clock,
    emails: &EmailSettings,
) -> Result<u64, DbErr> {
    let ids: Vec<Uuid> = account_ids
        .iter()
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if ids.is_empty() {
        return Ok(0);
    }
    let now = DateTime::<Utc>::from(clock.now());
    let mut inserted = 0_u64;
    for batch in ids.chunks(DEFAULT_BATCH) {
        inserted += ensure_batch_in(tx, batch, now, emails).await?;
    }
    Ok(inserted)
}

/// Inserts missing default digest settings across all existing accounts in bounded keyset batches.
pub async fn backfill_digest_settings(
    database: &Database,
    clock: &dyn Clock,
    emails: &EmailSettings,
) -> Result<u64, WriteError<DbErr>> {
    let mut after = None;
    let mut inserted = 0_u64;
    loop {
        let page = account_ids_page_in(database.connection(), after, DEFAULT_BATCH as u64).await?;
        let Some(&last) = page.last() else {
            break;
        };
        after = Some(last);
        let full_page = page.len() == DEFAULT_BATCH;
        let existing = DigestSettingRows::new(database.connection())
            .existing_accounts(&page)
            .await?;
        let missing: Vec<Uuid> = page
            .into_iter()
            .filter(|id| !existing.contains(id))
            .collect();
        if !missing.is_empty() {
            inserted += database
                .write(async |tx| ensure_digest_settings_in(tx, &missing, clock, emails).await)
                .await?;
        }
        if !full_page {
            break;
        }
    }
    Ok(inserted)
}

/// Returns an in-write change consumer that initializes digest defaults for new Personal accounts.
pub fn digest_defaults_consumer(
    clock: Arc<dyn Clock>,
    emails: EmailSettings,
) -> Arc<dyn ChangeConsumer> {
    Arc::new(DigestDefaultsConsumer { clock, emails })
}

const CONSUMER_NAME: &str = "notifications.digest_defaults";
// Fits one digest_setting bulk insert under SQLite's parameter cap and keeps pages within the write bound.
const DEFAULT_BATCH: usize = 100;
const PERSONAL_TENANT: &str = "personal";

struct DigestDefaultsConsumer {
    clock: Arc<dyn Clock>,
    emails: EmailSettings,
}

impl ChangeConsumer for DigestDefaultsConsumer {
    fn name(&self) -> &str {
        CONSUMER_NAME
    }

    fn in_write<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, AnyResult<()>> {
        Box::pin(async move {
            let accounts = personal_accounts(events)?;
            if !accounts.is_empty() {
                ensure_digest_settings_in(transaction, &accounts, &*self.clock, &self.emails)
                    .await?;
            }
            Ok(())
        })
    }

    fn after_commit(&self) -> Option<&dyn LogHandler> {
        None
    }
}

async fn ensure_batch_in(
    tx: &DatabaseTransaction,
    batch: &[Uuid],
    now: DateTime<Utc>,
    emails: &EmailSettings,
) -> Result<u64, DbErr> {
    // Lock account rows FOR KEY SHARE before reading deletion state to match Auth's lock order.
    let live = lock_live_accounts_key_share_in(tx, batch).await?;
    if live.is_empty() {
        return Ok(0);
    }
    let live_ids: Vec<Uuid> = live.keys().copied().collect();
    let deleting = deleting_accounts_in(tx, &live_ids).await?;
    let candidates: Vec<Uuid> = live_ids
        .into_iter()
        .filter(|id| !deleting.contains(id))
        .collect();
    if candidates.is_empty() {
        return Ok(0);
    }
    let scopes: Vec<_> = candidates.iter().map(|&id| account_scope(id)).collect();
    let deleted = deleted_scopes(tx, &scopes).await?;
    let eligible: Vec<Uuid> = candidates
        .into_iter()
        .filter(|&id| !is_deleted(account_scope(id), &deleted))
        .collect();
    if eligible.is_empty() {
        return Ok(0);
    }
    let rows = DigestSettingRows::new(tx);
    let existing = rows.existing_accounts(&eligible).await?;
    let missing: Vec<(Uuid, TimeZone)> = eligible
        .into_iter()
        .filter(|id| !existing.contains(id))
        .map(|id| Ok((id, parse_zone(id, &live[&id])?)))
        .collect::<Result<Vec<_>, DbErr>>()?;
    if missing.is_empty() {
        return Ok(0);
    }
    let missing_ids: Vec<Uuid> = missing.iter().map(|(id, _)| *id).collect();
    let sources = DeliveryRows::new(tx)
        .digest_sources_for_accounts(&missing_ids)
        .await?;
    let mut models = Vec::with_capacity(missing.len());
    for (account_id, zone) in missing {
        models.push(default_model(
            account_id,
            &zone,
            sources.get(&account_id),
            now,
            emails,
        )?);
    }
    rows.insert_missing_many(&models).await
}

fn default_model(
    account_id: Uuid,
    zone: &TimeZone,
    issued_sources: Option<&HashSet<String>>,
    now: DateTime<Utc>,
    emails: &EmailSettings,
) -> Result<ActiveModel, DbErr> {
    let mut progress = DigestProgress::default();
    let schedule = DigestSchedule {
        frequency: DigestFrequency::Daily,
        hour: emails.digest_hour,
        zone,
        emails,
    };
    let next = schedule.next_unissued_for_sources(issued_sources, now, &progress)?;
    let next_slot_at = progress.replace_next(next);
    let progress = progress.into_value()?;
    Ok(ActiveModel {
        account_id: Set(account_id),
        frequency: Set(DigestFrequency::Daily.to_value()),
        hour: Set(i16::from(emails.digest_hour)),
        skip_quiet: Set(true),
        next_slot_at: Set(next_slot_at),
        fanout: Set(None),
        progress: Set(progress),
        updated_at: Set(now.fixed_offset()),
    })
}

fn account_scope(account_id: Uuid) -> RowScopes {
    RowScopes::builder().account_id(account_id).build()
}

fn parse_zone(account_id: Uuid, zone_name: &str) -> Result<TimeZone, DbErr> {
    TimeZone::get(zone_name).map_err(|error| {
        DbErr::Custom(format!(
            "invalid time zone {zone_name:?} for account {account_id}: {error}"
        ))
    })
}

fn personal_accounts(events: &[Event]) -> AnyResult<Vec<Uuid>> {
    let mut accounts = Vec::new();
    for event in events {
        if event.kind == TENANT_CREATED.name
            && event.schema_version == TENANT_CREATED.version
            && event.metadata.get(TENANT_KIND).and_then(Value::as_str) == Some(PERSONAL_TENANT)
            && let Some(value) = event.metadata.get(CREATOR_ACCOUNT_ID)
            && let Some(account_id) = from_value::<Option<Uuid>>(value.clone())?
        {
            accounts.push(account_id);
        }
    }
    Ok(accounts)
}
