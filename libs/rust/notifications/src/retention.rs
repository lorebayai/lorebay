use std::collections::BTreeSet;
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    DEFAULT_PREVIOUS_EMAIL_CLEAN_UP_BATCH, remove_applied_previous_account_addresses,
};
use lorebay_core::{LibraryState, LiveBus};
use lorebay_database::{RetentionRule, WriteError};
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_types::Clock;
use sea_orm::{DatabaseTransaction, DbErr};
use thiserror::Error;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use crate::INBOX_KIND;
use crate::code_allocation::lock_counted_accounts;
use crate::generation::{GenerationState, remove_retired, retired_generation};
use crate::pipeline::{BusPublish, publish};
use crate::repository::notification::{NotificationRows, UpdateCandidate};
use crate::repository::notification_code::{CodeCandidate, NotificationCodeRows};
use crate::repository::notification_code_length::NotificationCodeLengthRows;
use crate::repository::notification_delivery::DeliveryRows;
use crate::repository::notification_generation::NotificationGenerationRows;
use crate::repository::notification_read::NotificationReadRows;
use crate::{EmailSettings, NotificationHistory};

/// The library lease for notification retention.
pub const NOTIFICATIONS_RETENTION_LEASE: LeaseKey = LeaseKey::new(9);
/// Expires Inbox updates, code holds and delivery intents, and removes a retired generation.
/// Updates go after `history.changes`, from the `NotificationHistory` among the job's parts.
pub struct NotificationRetentionJob {
    bus: Arc<dyn LiveBus>,
    clock: Arc<dyn Clock>,
    batches: Batches,
}

impl NotificationRetentionJob {
    pub fn new(bus: Arc<dyn LiveBus>, clock: Arc<dyn Clock>) -> Self {
        Self {
            bus,
            clock,
            batches: Batches::default(),
        }
    }

    /// Sets how many notifications and previous email addresses one clean-up step reads.
    pub fn with_batches(mut self, notifications: u64, previous_emails: u64) -> Self {
        self.batches = Batches {
            notifications,
            previous_emails,
        };
        self
    }
}

impl Debug for NotificationRetentionJob {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NotificationRetentionJob")
            .finish_non_exhaustive()
    }
}

impl Job for NotificationRetentionJob {
    fn key(&self) -> &str {
        "notifications_retention"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(NOTIFICATIONS_RETENTION_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick_context = context.clone();
        let bus = self.bus.clone();
        let clock = self.clock.clone();
        let batches = self.batches;
        let Some(history) = context.parts().get::<NotificationHistory>() else {
            return Box::pin(async {
                Err(anyhow!("notification retention needs NotificationHistory"))
            });
        };
        Box::pin(every(context, context.clean_up_every(), async move || {
            let tick_context = tick_context.clone();
            let bus = bus.clone();
            let clock = clock.clone();
            let window = TimeDelta::from_std(history.changes)?;
            sweep(&tick_context, &*bus, &*clock, window, batches).await
        }))
    }
}

/// Age-only rules for batch windows and assigned relay items.
pub fn retention_rules() -> Vec<RetentionRule> {
    vec![
        RetentionRule::builder()
            .table("notification_batch_window")
            .age_column("hour_started_at")
            .window(Duration::from_secs(2 * 3_600))
            .build(),
        RetentionRule::builder()
            .table("notification_relay_item")
            .age_column("kept_until")
            .window(Duration::ZERO)
            .build(),
    ]
}

// 250 was a conservative choice: even legacy SQLite's 999-parameter limit fit 332 three-column keys
// (3*332+1=997). Bundled SQLite allows 32,766 (and Postgres 65,535), so up to 1,000 (3,001 params) fits.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct Batches {
    notifications: u64,
    previous_emails: u64,
}

impl Default for Batches {
    fn default() -> Self {
        Self::builder()
            .notifications(EmailSettings::default().notification_clean_up_batch)
            .previous_emails(DEFAULT_PREVIOUS_EMAIL_CLEAN_UP_BATCH)
            .build()
    }
}

#[derive(Debug, Error)]
enum BatchError {
    // Typed runner diagnostics need the concrete database error in the source chain.
    #[error("{0}")]
    Database(#[from] DbErr),
    #[error(transparent)]
    Publish(#[from] BusPublish),
}

async fn sweep(
    context: &JobContext,
    bus: &dyn LiveBus,
    clock: &dyn Clock,
    window: TimeDelta,
    batches: Batches,
) -> Result<()> {
    sweep_previous_addresses(context, batches.previous_emails).await?;
    sweep_deliveries(
        context,
        DateTime::<Utc>::from(clock.now()),
        batches.notifications,
    )
    .await?;
    while !context.is_stopping() {
        if !context
            .step(sweep_batch(
                context,
                bus,
                clock,
                window,
                batches.notifications,
            ))
            .await?
        {
            break;
        }
    }
    sweep_retired(context, batches.notifications).await
}

async fn sweep_previous_addresses(context: &JobContext, batch: u64) -> Result<()> {
    let database = context.database();
    let Some(active) = context
        .step(
            NotificationGenerationRows::new(database.connection())
                .first_in(GenerationState::Active),
        )
        .await?
    else {
        return Ok(());
    };
    let library = context
        .parts()
        .get::<LibraryState>()
        .context("missing LibraryState")?;
    let mut after = None;
    while !context.is_stopping() {
        let page = context
            .step(remove_applied_previous_account_addresses(
                database,
                &library,
                &active.consumer,
                after,
                batch,
            ))
            .await?;
        let Some(next) = page.next else {
            break;
        };
        after = Some(next);
    }
    Ok(())
}

/// Removes a retired generation's updates, then its row and its instance's position.
async fn sweep_retired(context: &JobContext, batch: u64) -> Result<()> {
    let database = context.database();
    let Some(retired) = context
        .step(retired_generation(database.connection()))
        .await?
    else {
        return Ok(());
    };
    let mut after = None;
    while !context.is_stopping() {
        let write = database
            .write(async |tx| delete_retired_batch(tx, retired.generation, after, batch).await);
        let Some(last) = context.step(write).await? else {
            let write = database.write(async |tx| remove_retired(tx, &retired).await);
            context.step(write).await?;
            break;
        };
        after = Some(last);
    }
    Ok(())
}

async fn sweep_deliveries(context: &JobContext, now: DateTime<Utc>, batch: u64) -> Result<()> {
    let now = now.fixed_offset();
    let rows = DeliveryRows::new(context.database().connection());
    while !context.is_stopping() {
        let expired = context.step(rows.expired_slots(now, batch)).await?;
        if expired.is_empty() {
            break;
        }
        delete_deliveries(context, now, &expired).await?;
    }
    let mut after = None;
    while !context.is_stopping() {
        let page = context
            .step(rows.event_retention_page(now, after, batch))
            .await?;
        let Some(&(last, _)) = page.last() else {
            break;
        };
        after = Some(last);
        let prunable: Vec<_> = page
            .into_iter()
            .filter_map(|(id, prunable)| prunable.then_some(id))
            .collect();
        if !prunable.is_empty() {
            delete_deliveries(context, now, &prunable).await?;
        }
    }
    Ok(())
}

async fn delete_deliveries(
    context: &JobContext,
    now: DateTime<FixedOffset>,
    ids: &[Uuid],
) -> Result<()> {
    let write = context
        .database()
        .write(async |tx| DeliveryRows::new(tx).delete_prunable(now, ids).await);
    context.step(write).await?;
    Ok(())
}

async fn sweep_batch(
    context: &JobContext,
    bus: &dyn LiveBus,
    clock: &dyn Clock,
    window: TimeDelta,
    batch_size: u64,
) -> Result<bool> {
    let database = context.database();
    let work = database
        .write(async |transaction| delete_batch(transaction, bus, clock, window, batch_size).await);
    let more = match work.await {
        Ok(more) => more,
        Err(WriteError::Operation(BatchError::Publish(BusPublish(source)))) => {
            return Err(source.context("publishing notification retention hints failed"));
        }
        Err(error) => return Err(error.into()),
    };
    bus.drain(database, Duration::ZERO)
        .await
        .context("notification retention committed, but draining Inbox hints failed")?;
    Ok(more)
}

async fn delete_batch(
    transaction: &DatabaseTransaction,
    bus: &dyn LiveBus,
    clock: &dyn Clock,
    window: TimeDelta,
    batch_size: u64,
) -> Result<bool, BatchError> {
    let now = DateTime::<Utc>::from(clock.now());
    let cutoff = now
        .checked_sub_signed(window)
        .ok_or_else(|| {
            DbErr::Custom("notification retention cutoff is outside the timestamp range".into())
        })?
        .fixed_offset();
    let updates = NotificationRows::new(transaction);
    let codes = NotificationCodeRows::new(transaction);
    let batch = RetentionBatch::builder()
        .size(batch_size)
        .updates(updates.expired_before(cutoff, batch_size).await?)
        .expired(codes.expired_before(now.fixed_offset(), batch_size).await?)
        .pending(codes.awaiting_disappearance(batch_size).await?)
        .build();
    if batch.updates.is_empty() && batch.expired.is_empty() && batch.pending.is_empty() {
        return Ok(false);
    }
    lock_counted_accounts(transaction, &batch.accounts()).await?;
    codes.lock_codes(&batch.code_ids()).await?;
    // Sample after locking, and only anchor rows whose absence can be observed before this deletion.
    if !batch.pending.is_empty() {
        let held_until = DateTime::<Utc>::from(clock.now())
            .checked_add_signed(window)
            .ok_or_else(|| {
                DbErr::Custom("notification code hold is outside the timestamp range".into())
            })?;
        codes
            .anchor_hold(&batch.pending, held_until.fixed_offset())
            .await?;
    }
    let deleted = updates.delete_expired(cutoff, &batch.updates).await?;
    let (ids, recipients): (BTreeSet<_>, BTreeSet<_>) = deleted.into_iter().unzip();
    let newly_disappeared = hold_disappeared(transaction, ids).await?;
    let pruned: BTreeSet<_> = codes
        .delete_expired(now.fixed_offset(), &batch.expired)
        .await?
        .into_iter()
        .collect();
    if !pruned.is_empty() {
        NotificationCodeLengthRows::new(transaction)
            .recount(pruned, now.fixed_offset())
            .await?;
    }
    publish(bus, transaction, recipients, INBOX_KIND)
        .await
        .map_err(BusPublish)?;
    Ok(newly_disappeared || batch.is_full())
}

// No Inbox hint: no read shows a retired generation's updates.
async fn delete_retired_batch(
    transaction: &DatabaseTransaction,
    generation: i32,
    after: Option<Uuid>,
    batch: u64,
) -> Result<Option<Uuid>, DbErr> {
    let updates = NotificationRows::new(transaction);
    let rows = updates.generation_page(generation, after, batch).await?;
    let Some(&(last, _)) = rows.last() else {
        return Ok(None);
    };
    let accounts = rows.iter().map(|&(_, account)| account).collect();
    let ids: Vec<_> = rows.into_iter().map(|(id, _)| id).collect();
    lock_counted_accounts(transaction, &accounts).await?;
    NotificationCodeRows::new(transaction)
        .lock_codes(&ids)
        .await?;
    updates.delete_generation(generation, &ids).await?;
    // IDs the active generation also holds keep their read state and codes.
    hold_disappeared(transaction, ids.into_iter().collect()).await?;
    Ok(Some(last))
}

#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
struct RetentionBatch {
    size: u64,
    updates: Vec<UpdateCandidate>,
    expired: Vec<CodeCandidate>,
    pending: Vec<CodeCandidate>,
}

impl RetentionBatch {
    fn account_codes(&self) -> impl Iterator<Item = (Uuid, Uuid)> + '_ {
        self.updates
            .iter()
            .map(|&(id, _, account)| (id, account))
            .chain(self.expired.iter().copied())
            .chain(self.pending.iter().copied())
    }

    fn accounts(&self) -> BTreeSet<Uuid> {
        self.account_codes().map(|(_, account)| account).collect()
    }

    fn code_ids(&self) -> Vec<Uuid> {
        self.account_codes()
            .map(|(id, _)| id)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect()
    }

    fn is_full(&self) -> bool {
        [self.updates.len(), self.expired.len(), self.pending.len()]
            .iter()
            .any(|&count| count as u64 == self.size)
    }
}

pub(crate) async fn hold_disappeared(
    transaction: &DatabaseTransaction,
    mut ids: BTreeSet<Uuid>,
) -> Result<bool, DbErr> {
    if ids.is_empty() {
        return Ok(false);
    }
    let deleted: Vec<_> = ids.iter().copied().collect();
    let updates = NotificationRows::new(transaction);
    for id in updates.surviving_ids(&deleted).await? {
        ids.remove(&id);
    }
    if ids.is_empty() {
        return Ok(false);
    }
    let ids: Vec<_> = ids.into_iter().collect();
    // A fresh snapshot sees marks that committed while deletion waited for their parent locks.
    NotificationReadRows::new(transaction)
        .delete_disappeared(&ids)
        .await?;
    NotificationCodeRows::new(transaction)
        .mark_disappeared(&ids)
        .await?;
    Ok(true)
}
