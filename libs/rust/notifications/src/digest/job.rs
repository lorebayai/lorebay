use std::collections::{BTreeMap, HashMap};
use std::fmt::{self, Debug, Formatter};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use chrono::{DateTime, FixedOffset, Utc};
use futures_util::future::BoxFuture;
use jiff::tz::TimeZone;
use lorebay_jobs::{Job, JobContext, LeaseKey, ProcessRole, RunMode, every};
use lorebay_storage::restore_released_at;
use lorebay_types::Clock;
use sea_orm::{DatabaseTransaction, DbErr, Set, Unchanged};
use serde_json::{Value, from_value, to_value};
use tracing::warn;
use uuid::Uuid;

use super::{DigestProgress, DigestWindow, schedule_for};
use crate::delivery::{ACCOUNT_RECIPIENT, DIGEST_PURPOSE, PendingIntent};
use crate::entity::digest_setting::{ActiveModel as SettingUpdate, Model};
use crate::entity::notification_delivery::ActiveModel;
use crate::erasure::{RowScopes, deleted_scopes, is_deleted};
use crate::repository::digest_setting::DigestSettingRows;
use crate::repository::notification_delivery::{DeliveryRows, DigestSlotRead};
use crate::zone::{TIME_ZONE_UNAVAILABLE, require_time_zone};
use crate::{DIGEST_TYPE_KEY, EmailClass, EmailSettings, NotifierCapabilities, RecipientDirectory};

/// The library lease for digest scheduling.
pub const DIGEST_LEASE: LeaseKey = LeaseKey::new(7);
/// The default maximum number of accounts in one scheduling page (`capacity.advanced.batches.digest_page`).
pub const DIGEST_PAGE: u64 = 500;

/// Schedules one durable digest intent per account, tenant and period.
#[derive(Clone)]
pub struct DigestJob {
    directory: Arc<dyn RecipientDirectory>,
    clock: Arc<dyn Clock>,
    emails: EmailSettings,
    notifier: NotifierCapabilities,
}

impl DigestJob {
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
        if !self.notifier.offers_email(EmailClass::Activity) {
            return Ok(());
        }
        let now = DateTime::from(self.clock.now());
        let released = context
            .step(restore_released_at(context.database().connection()))
            .await?
            .map(|at| at.to_utc());
        let rows = DigestSettingRows::new(context.database().connection());
        let mut after = None;
        while !context.is_stopping() {
            let page = context
                .step(rows.recovering_page(after, self.emails.digest_page))
                .await?;
            let Some(last) = page.last() else { break };
            after = Some(last.account_id);
            self.process_page(context, page, (now, released)).await?;
        }

        let mut after = None;
        while !context.is_stopping() {
            let page = context
                .step(rows.due_page(now.fixed_offset(), after, self.emails.digest_page))
                .await?;
            let Some(last) = page.last() else { break };
            after = last.next_slot_at.map(|at| (at, last.account_id));
            self.process_page(context, page, (now, released)).await?;
        }
        Ok(())
    }

    async fn process_page(
        &self,
        context: &JobContext,
        mut page: Vec<Model>,
        (now, released): (DateTime<Utc>, Option<DateTime<Utc>>),
    ) -> Result<()> {
        let accounts: Vec<_> = page.iter().map(|setting| setting.account_id).collect();
        let deleting = context.step(self.directory.deleting(&accounts)).await?;
        page.retain(|setting| !deleting.contains(&setting.account_id));
        if page.is_empty() {
            return Ok(());
        }
        let planned = context
            .step(self.prepare_page(context, page, (now, released)))
            .await?;
        let database = context.database();
        let mut remaining = planned.as_slice();
        while let Some((first, rest)) = remaining.split_first() {
            if context.is_stopping() {
                break;
            }
            let count = whole_accounts(remaining, self.emails.emails_batch as usize);
            if count == 0 {
                self.write_large_account(context, first).await?;
                remaining = rest;
            } else {
                let (batch, rest) = remaining.split_at(count);
                context
                    .step(database.write(async |tx| self.write_whole_accounts(tx, batch).await))
                    .await?;
                remaining = rest;
            }
        }
        Ok(())
    }

    async fn prepare_page(
        &self,
        context: &JobContext,
        page: Vec<Model>,
        (now, released): (DateTime<Utc>, Option<DateTime<Utc>>),
    ) -> Result<Vec<DigestAccount>> {
        let page: Vec<_> = page
            .into_iter()
            .map(|setting| DigestAccount::from_setting(setting, (now, released), self.emails))
            .collect::<Result<_, _>>()?;
        let accounts: Vec<_> = page.iter().map(|work| work.setting.account_id).collect();
        let enable_zones: Vec<_> = page
            .iter()
            .filter(|work| work.advances_schedule())
            .map(|work| work.setting.account_id)
            .collect();
        let names = if enable_zones.is_empty() {
            HashMap::new()
        } else {
            self.directory.time_zones(&enable_zones).await?
        };
        let mut memberships = self.directory.tenants(&accounts).await?;
        let mut planned = Vec::with_capacity(page.len());
        let mut unavailable = 0;
        for mut work in page {
            let account = work.setting.account_id;
            if work.advances_schedule() {
                let Ok(zone) = require_time_zone(names.get(&account).map(String::as_str)) else {
                    unavailable += 1;
                    continue;
                };
                work.prepare_schedule(zone)?;
            }
            if work.window.is_some() {
                work.tenants = memberships
                    .remove(&account)
                    .unwrap_or_default()
                    .into_iter()
                    .collect();
            }
            planned.push(work);
        }
        if unavailable > 0 {
            warn!(unavailable, reason = %TIME_ZONE_UNAVAILABLE, "digest slots deferred until Profile zones are available");
        }
        let slots: Vec<_> = planned
            .iter()
            .filter_map(DigestAccount::recovery_scope)
            .collect();
        let mut issued = DeliveryRows::new(context.database().connection())
            .digest_slot_tenants(&slots)
            .await?;
        for work in &mut planned {
            if let Some(tenants) = issued.remove(&work.setting.account_id) {
                for tenant in tenants {
                    work.tenants.remove(&tenant);
                }
            }
        }
        Ok(planned)
    }

    async fn write_whole_accounts(
        &self,
        tx: &DatabaseTransaction,
        accounts: &[DigestAccount],
    ) -> Result<(), DbErr> {
        let rows = DigestSettingRows::new(tx);
        let ids: Vec<_> = accounts
            .iter()
            .map(|account| account.setting.account_id)
            .collect();
        let locked: HashMap<_, _> = rows
            .lock_many(&ids)
            .await?
            .into_iter()
            .map(|setting| (setting.account_id, setting))
            .collect();
        let eligible: Vec<_> = accounts
            .iter()
            .filter(|account| locked.get(&account.setting.account_id) == Some(&account.setting))
            .collect();
        let pairs: Vec<_> = eligible
            .iter()
            .flat_map(|account| {
                let id = account.setting.account_id;
                account
                    .tenants
                    .keys()
                    .map(move |&tenant| digest_scopes(id, tenant))
            })
            .collect();
        let deleted = deleted_scopes(tx, &pairs).await?;
        let mut intents = Vec::new();
        for account in &eligible {
            intents.extend(
                account.intents(account.tenants.iter().filter(|(tenant, _)| {
                    !is_deleted(
                        digest_scopes(account.setting.account_id, **tenant),
                        &deleted,
                    )
                })),
            );
        }
        let issued = DeliveryRows::new(tx)
            .insert_digest_intents(&intents)
            .await?;
        for account in eligible {
            self.finish(
                tx,
                account,
                &account.setting,
                issued.contains(&account.setting.account_id),
            )
            .await?;
        }
        Ok(())
    }

    async fn write_large_account(
        &self,
        context: &JobContext,
        account: &DigestAccount,
    ) -> Result<()> {
        let Some(window) = &account.window else {
            return Ok(());
        };
        let bookmark = to_value(window).map_err(invalid_bookmark)?;
        let mut expected = account.setting.fanout.as_ref();
        let tenants: Vec<_> = account.tenants.iter().collect();
        let mut chunks = tenants.chunks(self.emails.emails_batch as usize).peekable();
        while let Some(chunk) = chunks.next() {
            if context.is_stopping() {
                break;
            }
            let written = context
                .step(context.database().write(async |tx| {
                    let rows = DigestSettingRows::new(tx);
                    let Some(current) = rows.lock(account.setting.account_id).await? else {
                        return Ok::<_, DbErr>(false);
                    };
                    if current.fanout.as_ref() != expected
                        || expected.is_none() && current != account.setting
                    {
                        return Ok(false);
                    }
                    let scopes: Vec<_> = chunk
                        .iter()
                        .map(|(tenant, _)| digest_scopes(account.setting.account_id, **tenant))
                        .collect();
                    let deleted = deleted_scopes(tx, &scopes).await?;
                    let intents: Vec<_> = account
                        .intents(chunk.iter().copied().filter(|(tenant, _)| {
                            !is_deleted(
                                digest_scopes(account.setting.account_id, **tenant),
                                &deleted,
                            )
                        }))
                        .collect();
                    let issued = !DeliveryRows::new(tx)
                        .insert_digest_intents(&intents)
                        .await?
                        .is_empty();
                    if chunks.peek().is_none() {
                        self.finish(tx, account, &current, issued).await?;
                    } else {
                        account
                            .save_fanout(&rows, &current, &bookmark, issued)
                            .await?;
                    }
                    Ok(true)
                }))
                .await?;
            if !written {
                break;
            }
            expected = Some(&bookmark);
        }
        Ok(())
    }

    async fn finish(
        &self,
        tx: &DatabaseTransaction,
        account: &DigestAccount,
        current: &Model,
        issued: bool,
    ) -> Result<(), DbErr> {
        let mut change = SettingUpdate {
            account_id: Unchanged(current.account_id),
            ..Default::default()
        };
        let mut progress = account.progress_after_insert(current, issued)?;
        let owns_next_slot = account.advances_schedule()
            && current.next_slot_at == account.setting.next_slot_at
            && progress.next_period_key == account.progress.next_period_key;
        // Re-read the Profile zone on recovery if the slot stayed due during a change.
        let must_refresh = owns_next_slot && !same_schedule(current, &account.setting);
        if current.fanout.is_some() && !must_refresh {
            change.fanout = Set(None);
        }
        if owns_next_slot && !must_refresh {
            let schedule = schedule_for(
                current,
                account.zone.as_ref().ok_or_else(missing_zone)?,
                &self.emails,
            )?;
            let after = account
                .released
                .map_or(account.now, |at| account.now.max(at));
            let next = schedule
                .next_unissued(tx, current.account_id, after, &progress)
                .await?;
            change.next_slot_at = Set(progress.replace_next(next));
            change.updated_at = Set(account.now.fixed_offset());
        }
        set_progress(&mut change, current, progress)?;
        DigestSettingRows::new(tx).update(change).await
    }
}

impl Debug for DigestJob {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.debug_struct("DigestJob").finish_non_exhaustive()
    }
}

impl Job for DigestJob {
    fn key(&self) -> &str {
        "notifications_digest"
    }

    fn role(&self) -> ProcessRole {
        ProcessRole::Work
    }

    fn mode(&self) -> RunMode {
        RunMode::Leased(DIGEST_LEASE)
    }

    fn run<'a>(&'a self, context: &'a JobContext) -> BoxFuture<'a, Result<()>> {
        let tick_context = context.clone();
        let job = self.clone();
        // Poll at least twice per digest timer to avoid skipping a slot.
        let every_tick = (self.emails.digest_every / 2)
            .clamp(Duration::from_millis(250), self.emails.digest_plan);
        Box::pin(every(context, every_tick, async move || {
            let tick_context = tick_context.clone();
            let job = job.clone();
            job.tick(&tick_context).await
        }))
    }
}

struct DigestAccount {
    setting: Model,
    progress: DigestProgress,
    zone: Option<TimeZone>,
    now: DateTime<Utc>,
    released: Option<DateTime<Utc>>,
    original_slot: DateTime<FixedOffset>,
    window: Option<DigestWindow>,
    tenants: BTreeMap<Uuid, Uuid>,
    emails: EmailSettings,
}

impl DigestAccount {
    fn from_setting(
        setting: Model,
        (now, released): (DateTime<Utc>, Option<DateTime<Utc>>),
        emails: EmailSettings,
    ) -> Result<Self, DbErr> {
        let active = setting.fanout.as_ref().map(read_bookmark).transpose()?;
        let progress = DigestProgress::read(&setting, now)?;
        let original_slot = active
            .as_ref()
            .map(|window| window.at.fixed_offset())
            .or(setting.next_slot_at)
            .ok_or_else(|| DbErr::Custom("digest work has no slot".into()))?;
        Ok(Self {
            setting,
            progress,
            zone: None,
            now,
            released,
            original_slot,
            window: active.filter(|window| {
                now.signed_duration_since(window.at) <= emails.slot_give_up_after()
                    && released.is_none_or(|at| window.at > at)
            }),
            tenants: BTreeMap::new(),
            emails,
        })
    }

    fn advances_schedule(&self) -> bool {
        self.setting.next_slot_at == Some(self.original_slot)
    }

    fn prepare_schedule(&mut self, zone: TimeZone) -> Result<(), DbErr> {
        if self.setting.fanout.is_none() {
            self.window = schedule_for(&self.setting, &zone, &self.emails)?
                .due_window(&self.setting, &self.progress, self.now)?
                .filter(|window| {
                    !self
                        .progress
                        .issued_periods
                        .contains_key(&window.period_key)
                        && self.released.is_none_or(|at| window.at > at)
                });
        }
        self.zone = Some(zone);
        Ok(())
    }

    fn recovery_scope(&self) -> Option<DigestSlotRead<'_>> {
        self.setting.fanout.as_ref()?;
        let window = self.window.as_ref()?;
        Some((
            self.setting.account_id,
            window.at.fixed_offset(),
            &window.period_key,
        ))
    }

    fn intents<'a>(
        &'a self,
        tenants: impl Iterator<Item = (&'a Uuid, &'a Uuid)> + 'a,
    ) -> impl Iterator<Item = ActiveModel> + 'a {
        let account = self.setting.account_id;
        tenants.filter_map(move |(&tenant, &person)| {
            self.window.as_ref().map(|window| {
                let intent = PendingIntent {
                    recipient_id: account,
                    tenant_id: Some(tenant),
                    person_id: Some(person),
                    recipient_kind: ACCOUNT_RECIPIENT,
                    address: None,
                    type_key: DIGEST_TYPE_KEY,
                    class: EmailClass::Activity,
                    purpose: DIGEST_PURPOSE,
                    due_at: window.at,
                };
                let source = format!("digest:{account}:{tenant}{}", window.period_key);
                ActiveModel {
                    digest_period_started_at: Set(Some(window.cap_floor.fixed_offset())),
                    ..intent.for_slot(source, window.at, &self.emails, self.now)
                }
            })
        })
    }

    fn progress_after_insert(
        &self,
        current: &Model,
        issued: bool,
    ) -> Result<DigestProgress, DbErr> {
        let mut progress = DigestProgress::read(current, self.now)?;
        if let Some(window) = self.window.as_ref().filter(|_| issued) {
            progress.record_issued(window, self.now);
        }
        Ok(progress)
    }

    async fn save_fanout(
        &self,
        rows: &DigestSettingRows<'_, DatabaseTransaction>,
        current: &Model,
        bookmark: &Value,
        issued: bool,
    ) -> Result<(), DbErr> {
        let mut change = SettingUpdate {
            account_id: Unchanged(current.account_id),
            ..Default::default()
        };
        if current.fanout.is_none() {
            change.fanout = Set(Some(bookmark.clone()));
        }
        set_progress(
            &mut change,
            current,
            self.progress_after_insert(current, issued)?,
        )?;
        rows.update(change).await
    }
}

fn digest_scopes(account: Uuid, tenant: Uuid) -> RowScopes {
    RowScopes::builder()
        .tenant_id(tenant)
        .account_id(account)
        .build()
}

fn set_progress(
    change: &mut SettingUpdate,
    current: &Model,
    progress: DigestProgress,
) -> Result<(), DbErr> {
    let progress = progress.into_value()?;
    if current.progress != progress {
        change.progress = Set(progress);
    }
    Ok(())
}

fn read_bookmark(value: &Value) -> Result<DigestWindow, DbErr> {
    let window: DigestWindow = from_value(value.clone()).map_err(invalid_bookmark)?;
    if window.cap_floor >= window.at {
        return Err(invalid_bookmark("invalid digest window"));
    }
    Ok(window)
}

fn invalid_bookmark(_: impl fmt::Display) -> DbErr {
    DbErr::Custom("invalid digest fan-out bookmark".into())
}

fn same_schedule(current: &Model, prepared: &Model) -> bool {
    current.frequency == prepared.frequency
        && current.hour == prepared.hour
        && current.skip_quiet == prepared.skip_quiet
        && current.updated_at == prepared.updated_at
}

fn whole_accounts(accounts: &[DigestAccount], limit: usize) -> usize {
    let mut budget = limit;
    accounts
        .iter()
        .take(limit)
        .take_while(|account| {
            if let Some(left) = budget.checked_sub(account.tenants.len()) {
                budget = left;
                true
            } else {
                false
            }
        })
        .count()
}

fn missing_zone() -> DbErr {
    DbErr::Custom(TIME_ZONE_UNAVAILABLE.to_string())
}
