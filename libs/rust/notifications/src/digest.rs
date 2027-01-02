use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fmt::Display;
use std::iter::once;
use std::ops::Range;
use std::time::Duration;

use anyhow::Result as AnyResult;
use chrono::{DateTime, FixedOffset, TimeDelta, Utc};
use futures_util::future::{BoxFuture, ready};
use jiff::civil::{Date, Time};
use jiff::tz::{Offset, TimeZone};
use jiff::{Span, Timestamp};
use lorebay_database::{Database, WriteError};
use lorebay_messages::Message;
use lorebay_types::Clock;
use sea_orm::{ActiveEnum, DatabaseTransaction, DbErr, DeriveActiveEnum, EnumIter, Set, Unchanged};
use serde::{Deserialize, Serialize};
use serde_json::{Value, from_value, to_value};
use typed_builder::TypedBuilder;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::delivery::DIGEST_PURPOSE;
use crate::entity::digest_setting::{ActiveModel, Model};
use crate::preferences::write_preference;
use crate::repository::digest_setting::DigestSettingRows;
use crate::repository::notification_delivery::DeliveryRows;
use crate::zone::TIME_ZONE_UNAVAILABLE;
use crate::{Category, Choice, EmailSettings, RenderedText};

pub use defaults::*;
pub use job::*;

mod defaults;
mod job;

/// The timer duration that schedules digests on the reader's civil calendar.
pub const DEFAULT_DIGEST_TIMER: Duration = Duration::from_secs(DAY_SECONDS as u64);

/// Reads the requests and goals for a digest as its recipient.
pub trait DigestSections: Send + Sync {
    fn sections<'a>(&'a self, ask: &'a DigestAsk) -> BoxFuture<'a, AnyResult<DigestContributions>>;
}

/// The stable window and authorized Inbox contents supplied to the sections reader.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestAsk {
    pub account_id: Uuid,
    pub tenant_id: Uuid,
    pub person_id: Uuid,
    pub window: Range<DateTime<Utc>>,
    pub zone: TimeZone,
    pub updates: DigestUpdates,
}

/// The requests before the Inbox and, after it, the changed goals under each space's name.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestContributions {
    /// Every request waiting on the reader, in Waiting on you's order; the digest lists the first.
    pub requests: Vec<DigestRequest>,
    pub goals: Vec<DigestSpace>,
}

/// One request waiting on the reader.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestRequest {
    /// The subject names what waits, each line says who asks what, the preheader can head the mail,
    /// and the action links the request.
    pub text: RenderedText,
    pub blocking: bool,
    /// When it began to wait on the reader.
    pub waiting_since: DateTime<Utc>,
    /// Short question line for the daily email row; falls back to `text.subject`.
    #[builder(default = None)]
    pub question: Option<Message>,
    /// Subject-safe excerpt clipped to `emails.advanced.quote.line` before quoting; falls back to `question`.
    #[builder(default = None)]
    pub subject_question: Option<Message>,
    /// Who asks, for the muted line beneath the question.
    #[builder(default = None)]
    pub asker: Option<Message>,
}

/// One goal row for the weekly email, with its check bar and status line.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestGoal {
    pub name: Message,
    #[builder(default = None)]
    pub url: Option<Url>,
    #[builder(default = None)]
    pub checks_passed: Option<i64>,
    #[builder(default = None)]
    pub checks_total: Option<i64>,
    #[builder(default = None)]
    pub state: Option<String>,
    #[builder(default = None)]
    pub health: Option<String>,
    /// Leading state label (e.g. `Off track.` or `On track.`) placed before `note`.
    #[builder(default = None)]
    pub status_lead: Option<Message>,
    /// Whether `status_lead` renders bold in danger red (`Off track.`).
    #[builder(default = false)]
    pub status_danger: bool,
    #[builder(default = None)]
    pub note: Option<Message>,
}

/// One delivered result row for the daily clear-day email.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestResult {
    pub name: Message,
    #[builder(default = None)]
    pub maker: Option<Message>,
    #[builder(default = None)]
    pub url: Option<Url>,
}

/// One space's changed goals, headed by the space's name.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestSpace {
    pub name: String,
    pub goals: Vec<DigestGoal>,
    #[builder(default = None)]
    pub goals_url: Option<Url>,
    #[builder(default = 0)]
    pub more_count: usize,
    #[builder(default = 0)]
    pub off_track_count: usize,
    #[builder(default = 0)]
    pub at_risk_count: usize,
    #[builder(default = 0)]
    pub on_track_count: usize,
    #[builder(default = 0)]
    pub total_goals: usize,
    #[builder(default = 0)]
    pub done: i64,
    #[builder(default = 0)]
    pub failed: i64,
    #[builder(default = None)]
    pub more: Option<RenderedText>,
    #[builder(default = None)]
    pub outside: Option<RenderedText>,
}

/// One authorized unread Inbox item, rendered as the recipient.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestUpdateLine {
    pub text: RenderedText,
    pub occurred_at: DateTime<Utc>,
}

/// Up to five lines of authorized unread items and the total before the line limit.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestUpdates {
    pub lines: Vec<DigestUpdateLine>,
    pub total: u64,
    /// How many of the total the lines say: additions to spaces share one line.
    #[builder(default = 0)]
    pub listed: u64,
    #[builder(default = 0)]
    pub results: u64,
    #[builder(default = 0)]
    pub failed_tasks: u64,
    #[builder(default = 0)]
    pub changed_goals: u64,
    /// Total unread goal notification events before deduplicating by goal ID.
    #[builder(default = 0)]
    pub goal_events: u64,
    #[builder(default = BTreeSet::new())]
    pub goal_ids: BTreeSet<Uuid>,
    /// Counts of finished events per task ID included in `results`.
    #[builder(default = BTreeMap::new())]
    pub counted_results: BTreeMap<Uuid, u64>,
    /// Counts of failed events per task ID included in `failed_tasks`.
    #[builder(default = BTreeMap::new())]
    pub counted_failed: BTreeMap<Uuid, u64>,
    #[builder(default = Vec::new())]
    pub result_rows: Vec<DigestResult>,
}

/// Adds no requests or goals to an Inbox digest.
pub struct NoDigestSections;

#[derive(
    Clone, Copy, Debug, DeriveActiveEnum, Deserialize, EnumIter, Eq, PartialEq, Serialize, ToSchema,
)]
#[serde(rename_all = "snake_case")]
#[sea_orm(rs_type = "String", db_type = "Text")]
pub enum DigestFrequency {
    #[sea_orm(string_value = "daily")]
    Daily,
    #[sea_orm(string_value = "off")]
    Off,
    #[sea_orm(string_value = "weekly")]
    Weekly,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QuietDays {
    Send,
    Skip,
}

/// The account's digest schedule, in its current Profile time zone.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct DigestSetting {
    pub account_id: Uuid,
    pub frequency: DigestFrequency,
    pub hour: u8,
    pub quiet_days: QuietDays,
    pub zone: TimeZone,
}

impl DigestSections for NoDigestSections {
    fn sections<'a>(
        &'a self,
        _ask: &'a DigestAsk,
    ) -> BoxFuture<'a, AnyResult<DigestContributions>> {
        Box::pin(ready(Ok(DigestContributions::default())))
    }
}

/// Stores the digest schedule and the corresponding email choice together.
pub async fn set_digest_setting(
    database: &Database,
    setting: &DigestSetting,
    clock: &dyn Clock,
    emails: &EmailSettings,
) -> Result<(), WriteError<DbErr>> {
    database
        .write(async |tx| {
            set_digest_setting_in(tx, setting, DateTime::from(clock.now()), emails).await
        })
        .await
}

pub(crate) async fn set_digest_setting_in(
    tx: &DatabaseTransaction,
    setting: &DigestSetting,
    now: DateTime<Utc>,
    emails: &EmailSettings,
) -> Result<(), DbErr> {
    let rows = DigestSettingRows::new(tx);
    let current = lock_for_setting(&rows, setting.account_id, now).await?;
    let schedule = DigestSchedule {
        frequency: setting.frequency,
        hour: setting.hour,
        zone: &setting.zone,
        emails,
    };
    let mut progress = DigestProgress::read(&current, now)?;
    let frequency = setting.frequency.to_value();
    let hour = i16::from(setting.hour);
    let next = schedule
        .after_schedule_change(tx, &current, &progress, now)
        .await?;
    let next_slot_at = progress.replace_next(next);
    let progress = progress.into_value()?;
    let skip_quiet = setting.quiet_days == QuietDays::Skip;
    if current.frequency != frequency
        || current.hour != hour
        || current.skip_quiet != skip_quiet
        || current.next_slot_at != next_slot_at
        || current.progress != progress
    {
        rows.update(ActiveModel {
            account_id: Unchanged(setting.account_id),
            frequency: Set(frequency),
            hour: Set(hour),
            skip_quiet: Set(skip_quiet),
            next_slot_at: Set(next_slot_at),
            progress: Set(progress),
            updated_at: Set(now.fixed_offset()),
            ..Default::default()
        })
        .await?;
    }
    let choice = match setting.frequency {
        DigestFrequency::Off => Choice::Off,
        DigestFrequency::Daily | DigestFrequency::Weekly => Choice::On,
    };
    write_preference(tx, setting.account_id, Category::Digest, choice, now).await
}

const DAY_SECONDS: i64 = 86_400;
const HOUR_SECONDS: i64 = 3_600;
const WEEK_DAYS: i64 = 7;
// 1970-01-05 00:00 UTC, the first Monday of the Unix epoch.
const SCALED_EPOCH_MICROS: i64 = 4 * DAY_SECONDS * 1_000_000;

pub(crate) struct DigestSchedule<'a> {
    pub(crate) frequency: DigestFrequency,
    pub(crate) hour: u8,
    pub(crate) zone: &'a TimeZone,
    pub(crate) emails: &'a EmailSettings,
}

pub(crate) struct DigestSlot {
    pub(crate) window: DigestWindow,
    next_period: DateTime<Utc>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DigestWindow {
    pub(crate) at: DateTime<Utc>,
    pub(crate) period_key: String,
    pub(crate) cap_floor: DateTime<Utc>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    scaled_period_end: Option<DateTime<Utc>>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct DigestProgress {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_period_key: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    issued_periods: BTreeMap<String, DateTime<Utc>>,
}

impl DigestProgress {
    fn read(setting: &Model, now: DateTime<Utc>) -> Result<Self, DbErr> {
        let mut progress: Self = setting
            .progress
            .clone()
            .map(from_value)
            .transpose()
            .map_err(invalid_progress)?
            .unwrap_or_default();
        progress.issued_periods.retain(|_, end| *end > now);
        Ok(progress)
    }

    fn into_value(self) -> Result<Option<Value>, DbErr> {
        if self.next_period_key.is_none() && self.issued_periods.is_empty() {
            return Ok(None);
        }
        to_value(self).map(Some).map_err(invalid_progress)
    }

    fn replace_next(&mut self, next: Option<DigestWindow>) -> Option<DateTime<FixedOffset>> {
        self.next_period_key = next.as_ref().map(|window| window.period_key.clone());
        next.map(|window| window.at.fixed_offset())
    }

    fn record_issued(&mut self, window: &DigestWindow, now: DateTime<Utc>) {
        // A live scaled period can outlast the delivery intent that established its issuance.
        if let Some(end) = window.scaled_period_end.filter(|end| *end > now) {
            self.issued_periods.insert(window.period_key.clone(), end);
        }
    }
}

impl DigestSchedule<'_> {
    async fn after_schedule_change(
        &self,
        tx: &DatabaseTransaction,
        current: &Model,
        progress: &DigestProgress,
        now: DateTime<Utc>,
    ) -> Result<Option<DigestWindow>, DbErr> {
        if current.frequency == self.frequency.to_value()
            && current.hour == i16::from(self.hour)
            && let Some(due) = self.due_window(current, progress, now)?
        {
            return Ok(Some(due));
        }
        self.next_unissued(tx, current.account_id, now, progress)
            .await
    }

    async fn next_unissued(
        &self,
        tx: &DatabaseTransaction,
        account_id: Uuid,
        now: DateTime<Utc>,
        progress: &DigestProgress,
    ) -> Result<Option<DigestWindow>, DbErr> {
        let rows = DeliveryRows::new(tx);
        let mut reference = now;
        while let Some(slot) = self.slot_in_period(reference)? {
            if is_candidate_slot(&slot, now, progress)
                && !rows
                    .has_slot_period(account_id, DIGEST_PURPOSE, &slot.window.period_key)
                    .await?
            {
                return Ok(Some(slot.window));
            }
            reference = slot.next_period;
        }
        Ok(None)
    }

    fn next_unissued_for_sources(
        &self,
        sources: Option<&HashSet<String>>,
        now: DateTime<Utc>,
        progress: &DigestProgress,
    ) -> Result<Option<DigestWindow>, DbErr> {
        let mut reference = now;
        while let Some(slot) = self.slot_in_period(reference)? {
            if is_candidate_slot(&slot, now, progress)
                && !sources.is_some_and(|keys| {
                    keys.iter()
                        .any(|key| key.ends_with(&slot.window.period_key))
                })
            {
                return Ok(Some(slot.window));
            }
            reference = slot.next_period;
        }
        Ok(None)
    }

    fn due_window(
        &self,
        setting: &Model,
        progress: &DigestProgress,
        now: DateTime<Utc>,
    ) -> Result<Option<DigestWindow>, DbErr> {
        let Some(at) = setting.next_slot_at.map(|at| at.to_utc()) else {
            return Ok(None);
        };
        let Some(period_key) = progress.next_period_key.as_deref() else {
            return Ok(None);
        };
        if at > now || now.signed_duration_since(at) > self.emails.slot_give_up_after() {
            return Ok(None);
        }
        self.window_at(at, period_key)
    }

    fn window_at(
        &self,
        at: DateTime<Utc>,
        period_key: &str,
    ) -> Result<Option<DigestWindow>, DbErr> {
        let Some(slot) = self.slot_in_period(at)? else {
            return Ok(None);
        };
        if slot.window.at == at && slot.window.period_key == period_key {
            return Ok(Some(slot.window));
        }
        let Some(days) = self
            .days()
            .filter(|_| self.emails.digest_every == DEFAULT_DIGEST_TIMER)
        else {
            return Ok(None);
        };
        // Resolving a gap can move the selected hour across local midnight.
        let previous = self
            .calendar_start(at, days)?
            .checked_sub(Span::new().days(days))
            .map_err(schedule_error)?;
        let slot = self.calendar_slot(previous, days)?;
        Ok((slot.window.at == at && slot.window.period_key == period_key).then_some(slot.window))
    }

    /// The slot in the period containing the reference, even if its phase has passed.
    pub(crate) fn slot_in_period(
        &self,
        reference: DateTime<Utc>,
    ) -> Result<Option<DigestSlot>, DbErr> {
        if self.hour > 23 {
            return Err(DbErr::Custom("digest hour is outside 0 to 23".into()));
        }
        let Some(days) = self.days() else {
            return Ok(None);
        };
        if self.emails.digest_every == DEFAULT_DIGEST_TIMER {
            self.calendar_slot(self.calendar_start(reference, days)?, days)
                .map(Some)
        } else {
            self.scaled_slot(reference, days).map(Some)
        }
    }

    fn days(&self) -> Option<i64> {
        match self.frequency {
            DigestFrequency::Daily => Some(1),
            DigestFrequency::Off => None,
            DigestFrequency::Weekly => Some(WEEK_DAYS),
        }
    }

    fn calendar_start(&self, reference: DateTime<Utc>, days: i64) -> Result<Date, DbErr> {
        let local = timestamp(reference)?
            .to_zoned_datetime(self.zone.clone())
            .date();
        if days == WEEK_DAYS {
            local
                .checked_sub(Span::new().days(local.weekday().to_monday_zero_offset()))
                .map_err(schedule_error)
        } else {
            Ok(local)
        }
    }

    fn calendar_slot(&self, start: Date, days: i64) -> Result<DigestSlot, DbErr> {
        let next = start
            .checked_add(Span::new().days(days))
            .map_err(schedule_error)?;
        let time = Time::new(self.hour as i8, 0, 0, 0).map_err(schedule_error)?;
        let at = civil_instant(self.zone, start, time)?;
        let mut previous = start
            .checked_sub(Span::new().days(days))
            .map_err(schedule_error)?;
        let mut cap_floor = civil_instant(self.zone, previous, time)?;
        // A zone can skip a whole date, resolving two civil slots to one instant.
        while cap_floor >= at {
            previous = previous
                .checked_sub(Span::new().days(days))
                .map_err(schedule_error)?;
            cap_floor = civil_instant(self.zone, previous, time)?;
        }
        Ok(DigestSlot {
            window: DigestWindow {
                at,
                period_key: format!(":{}:calendar:{start}", self.frequency.to_value()),
                cap_floor,
                scaled_period_end: None,
            },
            next_period: civil_instant(self.zone, next, Time::MIN)?,
        })
    }

    fn scaled_slot(&self, reference: DateTime<Utc>, days: i64) -> Result<DigestSlot, DbErr> {
        let day = i64::try_from(self.emails.digest_every.as_micros()).map_err(schedule_error)?;
        let period = day
            .checked_mul(days)
            .filter(|&value| value > 0)
            .ok_or_else(timestamp_range)?;
        let offset_from_epoch = reference.timestamp_micros() - SCALED_EPOCH_MICROS;
        let ordinal = offset_from_epoch.div_euclid(period);
        let start = reference
            .timestamp_micros()
            .checked_sub(offset_from_epoch.rem_euclid(period))
            .ok_or_else(timestamp_range)?;
        let start_stamp = Timestamp::from_microsecond(start).map_err(schedule_error)?;
        let offset = i64::from(self.zone.to_offset(start_stamp).seconds());
        let local_slot_seconds = i64::from(self.hour) * HOUR_SECONDS;
        let phase = (local_slot_seconds - offset).rem_euclid(days * DAY_SECONDS);
        let micros = i64::try_from(i128::from(phase) * i128::from(day) / i128::from(DAY_SECONDS))
            .map_err(schedule_error)?;
        let at = start
            .checked_add(micros)
            .and_then(DateTime::from_timestamp_micros)
            .ok_or_else(timestamp_range)?;
        let next_period = start
            .checked_add(period)
            .and_then(DateTime::from_timestamp_micros)
            .ok_or_else(timestamp_range)?;
        Ok(DigestSlot {
            window: DigestWindow {
                at,
                period_key: format!(":{}:scaled:{day}:{ordinal}", self.frequency.to_value()),
                cap_floor: at
                    .checked_sub_signed(TimeDelta::microseconds(period))
                    .ok_or_else(timestamp_range)?,
                scaled_period_end: Some(next_period),
            },
            next_period,
        })
    }
}

pub(crate) async fn reschedule_digest(
    tx: &DatabaseTransaction,
    account_id: Uuid,
    zone: Option<&TimeZone>,
    emails: &EmailSettings,
    now: DateTime<Utc>,
) -> anyhow::Result<()> {
    let rows = DigestSettingRows::new(tx);
    let Some(setting) = rows.lock(account_id).await? else {
        return Ok(());
    };
    let frequency = DigestFrequency::try_from_value(&setting.frequency)?;
    if frequency == DigestFrequency::Off {
        return Ok(());
    }
    // The schedule may have been enabled since the prewrite zone read.
    let schedule = schedule_for(&setting, zone.ok_or(TIME_ZONE_UNAVAILABLE)?, emails)?;
    let mut progress = DigestProgress::read(&setting, now)?;
    let next = schedule
        .after_schedule_change(tx, &setting, &progress, now)
        .await?;
    let next_slot_at = progress.replace_next(next);
    let progress = progress.into_value()?;
    // The job may have already read the former Profile zone even if the due phase is identical.
    rows.update(ActiveModel {
        account_id: Unchanged(account_id),
        next_slot_at: Set(next_slot_at),
        progress: Set(progress),
        updated_at: Set(now.fixed_offset()),
        ..Default::default()
    })
    .await?;
    Ok(())
}

pub(crate) struct LocalDay {
    pub(crate) ends_at: DateTime<Utc>,
    pub(crate) ranges: Vec<Range<DateTime<Utc>>>,
}

pub(crate) fn local_day(at: DateTime<Utc>, zone: &TimeZone) -> Result<LocalDay, DbErr> {
    let date = timestamp(at)?.to_zoned_datetime(zone.clone()).date();
    let next = date.tomorrow().map_err(schedule_error)?;
    Ok(LocalDay {
        ends_at: civil_instant(zone, next, Time::MIN)?,
        ranges: day_ranges(zone, date, next)?,
    })
}

fn day_ranges(zone: &TimeZone, date: Date, next: Date) -> Result<Vec<Range<DateTime<Utc>>>, DbErr> {
    let start = date.to_datetime(Time::MIN);
    let end = next.to_datetime(Time::MIN);
    let mut from = Offset::MAX.to_timestamp(start).map_err(schedule_error)?;
    let through = Offset::MIN.to_timestamp(end).map_err(schedule_error)?;
    let mut ranges = Vec::new();
    // A transition across midnight can move the clock into or out of this date.
    let boundaries = zone
        .following(from)
        .map(|change| change.timestamp())
        .take_while(|&change| change < through)
        .chain(once(through));
    for to in boundaries {
        let offset = zone.to_offset(from);
        let first = from.max(offset.to_timestamp(start).map_err(schedule_error)?);
        let last = to.min(offset.to_timestamp(end).map_err(schedule_error)?);
        if first < last {
            ranges.push(utc(first)?..utc(last)?);
        }
        from = to;
    }
    Ok(ranges)
}

fn timestamp(at: DateTime<Utc>) -> Result<Timestamp, DbErr> {
    Timestamp::from_microsecond(at.timestamp_micros()).map_err(schedule_error)
}

fn civil_instant(zone: &TimeZone, date: Date, time: Time) -> Result<DateTime<Utc>, DbErr> {
    // Jiff advances through gaps and selects the earlier instant in an overlap.
    let resolved = zone
        .to_timestamp(date.to_datetime(time))
        .map_err(schedule_error)?;
    utc(resolved)
}

fn is_candidate_slot(slot: &DigestSlot, now: DateTime<Utc>, progress: &DigestProgress) -> bool {
    slot.window.at > now
        && !progress
            .issued_periods
            .contains_key(&slot.window.period_key)
}

fn utc(at: Timestamp) -> Result<DateTime<Utc>, DbErr> {
    DateTime::from_timestamp_micros(at.as_microsecond()).ok_or_else(timestamp_range)
}

fn schedule_error(error: impl Display) -> DbErr {
    DbErr::Custom(format!("invalid digest schedule: {error}"))
}

fn timestamp_range() -> DbErr {
    DbErr::Custom("digest slot is outside the timestamp range".into())
}

fn invalid_progress(_: serde_json::Error) -> DbErr {
    DbErr::Custom("invalid digest schedule progress".into())
}

async fn lock_for_setting(
    rows: &DigestSettingRows<'_, DatabaseTransaction>,
    account_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Model, DbErr> {
    if let Some(current) = rows.lock(account_id).await? {
        return Ok(current);
    }
    rows.insert_missing(ActiveModel {
        account_id: Set(account_id),
        frequency: Set(DigestFrequency::Off.to_value()),
        hour: Set(0),
        skip_quiet: Set(false),
        updated_at: Set(now.fixed_offset()),
        ..Default::default()
    })
    .await?;
    rows.lock(account_id)
        .await?
        .ok_or_else(|| DbErr::RecordNotFound("digest setting disappeared while saving".into()))
}

fn schedule_for<'a>(
    setting: &Model,
    zone: &'a TimeZone,
    emails: &'a EmailSettings,
) -> Result<DigestSchedule<'a>, DbErr> {
    Ok(DigestSchedule {
        frequency: DigestFrequency::try_from_value(&setting.frequency)?,
        hour: u8::try_from(setting.hour).map_err(schedule_error)?,
        zone,
        emails,
    })
}
