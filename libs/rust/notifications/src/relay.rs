use std::collections::BTreeSet;
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;

use anyhow::Result;
use chrono::{DateTime, SubsecRound, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_storage::restore_released_at;
use lorebay_types::Clock;
use sea_orm::{DatabaseTransaction, DbErr, Set};
use tracing::warn;
use uuid::Uuid;

use crate::code_allocation::lock_code_accounts;
use crate::delivery::{ACCOUNT_RECIPIENT, PendingIntent, RELAY_PURPOSE, SLOT_KEEP};
use crate::digest::{LocalDay, local_day};
use crate::entity::notification_delivery::ActiveModel;
use crate::erasure::{RowScopes, deleted_scopes};
use crate::repository::notification_delivery::DeliveryRows;
use crate::repository::notification_relay_item::{RelayItemRows, RelayPartition};
use crate::zone::{TIME_ZONE_UNAVAILABLE, require_time_zone};
use crate::{
    EmailClass, EmailSettings, NotifierCapabilities, RELAY_COPY_TYPE_KEY, RecipientDirectory,
};

/// The library lease for relay copy scheduling.
pub const RELAY_COPY_LEASE: LeaseKey = LeaseKey::new(6);

/// Schedules the outstanding decisions in each recipient's namespace as one copy.
#[derive(Clone)]
pub struct RelayCopyJob {
    directory: Arc<dyn RecipientDirectory>,
    clock: Arc<dyn Clock>,
    emails: EmailSettings,
    notifier: NotifierCapabilities,
}

impl RelayCopyJob {
    pub fn new(
        directory: Arc<dyn RecipientDirectory>,
        clock: Arc<dyn Clock>,
        emails: EmailSettings,
        notifier: NotifierCapabilities,
    ) -> Self {
        Self {
            directory,
            clock,
            emails,
            notifier,
        }
    }

    async fn tick(&self, context: &JobContext) -> Result<()> {
        if !self.notifier.offers_email(EmailClass::Transactional) {
            return Ok(());
        }
        let now = DateTime::<Utc>::from(self.clock.now()).trunc_subsecs(6);
        let released = context
            .step(restore_released_at(context.database().connection()))
            .await?
            .map(|at| at.to_utc());
        let rows = RelayItemRows::new(context.database().connection());
        let mut after = None;
        while !context.is_stopping() {
            let page = context
                .step(rows.unassigned_partitions(after, self.emails.emails_batch))
                .await?;
            let Some(&last) = page.last() else { break };
            after = Some(last);
            self.schedule_page(context, page, now, released).await?;
        }
        Ok(())
    }

    async fn schedule_page(
        &self,
        context: &JobContext,
        page: Vec<RelayPartition>,
        now: DateTime<Utc>,
        released: Option<DateTime<Utc>>,
    ) -> Result<()> {
        let accounts: Vec<_> = page
            .iter()
            .map(|partition| partition.account)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        let deleting = context.step(self.directory.deleting(&accounts)).await?;
        let accounts: Vec<_> = accounts
            .into_iter()
            .filter(|account| !deleting.contains(account))
            .collect();
        let zones = if accounts.is_empty() {
            Default::default()
        } else {
            context.step(self.directory.time_zones(&accounts)).await?
        };
        let mut unavailable = 0;
        for partition in page {
            if context.is_stopping() {
                break;
            }
            if deleting.contains(&partition.account) {
                continue;
            }
            let Ok(zone) = require_time_zone(zones.get(&partition.account).map(String::as_str))
            else {
                unavailable += 1;
                continue;
            };
            context
                .step(context.database().write(async |tx| {
                    schedule_partition(tx, partition, (now, released), &zone, &self.emails).await
                }))
                .await?;
        }
        if unavailable > 0 {
            warn!(unavailable, reason = %TIME_ZONE_UNAVAILABLE, "relay slots deferred until Profile zones are available");
        }
        Ok(())
    }
}

impl Debug for RelayCopyJob {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayCopyJob")
            .finish_non_exhaustive()
    }
}

impl Job for RelayCopyJob {
    fn key(&self) -> &str {
        "notifications_relay_copy"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(RELAY_COPY_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick_context = context.clone();
        let job = self.clone();
        Box::pin(every(context, self.emails.relay_copy, async move || {
            let tick_context = tick_context.clone();
            let job = job.clone();
            job.tick(&tick_context).await
        }))
    }
}

async fn schedule_partition(
    tx: &DatabaseTransaction,
    partition: RelayPartition,
    (now, released): (DateTime<Utc>, Option<DateTime<Utc>>),
    zone: &TimeZone,
    emails: &EmailSettings,
) -> Result<(), DbErr> {
    let scopes = RowScopes::builder()
        .tenant_id(partition.tenant)
        .account_id(partition.account)
        .build();
    if !deleted_scopes(tx, &[scopes]).await?.is_empty() {
        // The tenant's or account's purge removes the items.
        return Ok(());
    }
    // Classification by the consumer and assignment by this job must see each other's commits.
    // Storage's purge wait outlasts the tombstone's write and this one, so the account's purge removes a counter made here.
    lock_code_accounts(tx, &BTreeSet::from([partition.account]), now).await?;
    let items = RelayItemRows::new(tx);
    if let Some(at) = released {
        items.drop_before(partition, at.fixed_offset()).await?;
    }
    let mut from = None;
    while let Some(at) = items.first_unassigned(partition, from).await? {
        let at = at.to_utc();
        let day = local_day(at, zone)?;
        let due = (day.ends_at <= now).then_some(&day);
        if schedule_copy(tx, partition, now, due, emails).await? {
            continue;
        }
        // A clock change across midnight can return to an earlier date after this range.
        let Some(span) = day.ranges.iter().find(|span| span.contains(&at)) else {
            return Err(DbErr::Custom(
                "relay decision falls outside its local day".into(),
            ));
        };
        if span.end > now {
            break;
        }
        from = Some(span.end);
    }
    Ok(())
}

async fn schedule_copy(
    tx: &DatabaseTransaction,
    partition: RelayPartition,
    now: DateTime<Utc>,
    held_day: Option<&LocalDay>,
    emails: &EmailSettings,
) -> Result<bool, DbErr> {
    let items = RelayItemRows::new(tx);
    let id = Uuid::now_v7();
    if items.assign(partition, id, now, held_day).await? == 0 {
        return Ok(false);
    }
    let (decided_at, event, kept_until) = items
        .first_assigned(id)
        .await?
        .ok_or_else(|| DbErr::Custom("relay copy lost its assigned decisions".into()))?;
    let slot = kept_until.to_utc() - SLOT_KEEP;
    let source = format!(
        "relay:{}:{}-{event}",
        partition.person,
        decided_at.timestamp_micros()
    );
    let intent = PendingIntent {
        recipient_id: partition.account,
        tenant_id: Some(partition.tenant),
        person_id: Some(partition.person),
        recipient_kind: ACCOUNT_RECIPIENT,
        address: None,
        type_key: RELAY_COPY_TYPE_KEY,
        class: EmailClass::Transactional,
        purpose: RELAY_PURPOSE,
        due_at: slot,
    };
    let intent = ActiveModel {
        id: Set(id),
        ..intent.for_slot(source, slot, emails, now)
    };
    // Claimers cannot see the intent until the whole partition's assignment commits.
    DeliveryRows::new(tx).insert_relay(intent).await?;
    Ok(true)
}
