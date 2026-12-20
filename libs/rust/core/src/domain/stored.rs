use chrono::DateTime;
use sea_orm::DbErr;
use sea_orm::prelude::{DateTimeWithTimeZone, Uuid};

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

pub(crate) fn stored_micros(micros: i64) -> Option<DateTimeWithTimeZone> {
    valid_wire_time(micros.div_euclid(1_000))
        .then(|| DateTime::from_timestamp_micros(micros))
        .flatten()
        .map(|time| time.fixed_offset())
}

pub(crate) fn valid_wire_time(millis: i64) -> bool {
    (0..=MAX_WIRE_TIME).contains(&millis) && stored_time(millis).is_ok()
}

pub(crate) fn wire_time(time: DateTimeWithTimeZone) -> i64 {
    time.timestamp_millis()
}

const MAX_WIRE_TIME: i64 = 253_402_300_799_999;
