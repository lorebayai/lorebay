use std::time::Duration;

use chrono::DateTime;
use sea_orm::DbErr;
use sea_orm::prelude::{DateTimeWithTimeZone, Uuid};

pub(crate) const DAY_MILLIS: i64 = 86_400_000;
pub(crate) const HOUR_MILLIS: i64 = 3_600_000;

/// Truncates Unix milliseconds down to the enclosing step since the epoch.
pub(crate) fn truncate_to(at: i64, step: Duration) -> i64 {
    at - at.rem_euclid(millis(step).max(1))
}

/// The step a last use is saved in: an hour, or less, so a sign-in in use never reads as idle.
pub(crate) fn use_step(idle: Duration, access_token: Duration) -> Duration {
    let step = idle.saturating_sub(access_token) / 2;
    step.clamp(Duration::from_millis(1), Duration::from_secs(3_600))
}

/// `duration` in milliseconds, as far as they reach.
pub(crate) fn millis(duration: Duration) -> i64 {
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

/// The UUID a write stores; a type error when the supplied ID is malformed.
pub(crate) fn require_stored_id(id: &str) -> Result<Uuid, DbErr> {
    stored_id(id).ok_or_else(|| DbErr::Type(format!("Invalid stored ID: {id}")))
}

/// None when a wire ID is malformed, so a lookup answers not found.
pub(crate) fn stored_id(id: &str) -> Option<Uuid> {
    Uuid::parse_str(id)
        .ok()
        .filter(|parsed| parsed.hyphenated().to_string() == id)
}

/// Unix milliseconds as UTC; a type error when outside the database time range.
pub(crate) fn stored_time(millis: i64) -> Result<DateTimeWithTimeZone, DbErr> {
    DateTime::from_timestamp_millis(millis)
        .map(|time| time.fixed_offset())
        .ok_or_else(|| DbErr::Type(format!("Invalid stored Unix milliseconds: {millis}")))
}

pub(crate) fn wire_time(time: DateTimeWithTimeZone) -> i64 {
    time.timestamp_millis()
}
