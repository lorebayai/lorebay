use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Utc};
use jiff::tz::{Offset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};
use lorebay_core::HandlerFailure;
use uuid::Uuid;

use crate::RecipientDirectory;

pub(crate) const TIME_ZONE_UNAVAILABLE: HandlerFailure = HandlerFailure {
    code: "time_zone_unavailable",
    step: Some("time_zones"),
};

pub(crate) fn zoned_time(at: DateTime<Utc>, zone: &TimeZone) -> String {
    let Ok(timestamp) = Timestamp::from_second(at.timestamp()) else {
        return at.format("%H:%M UTC on %B %-d, %Y").to_string();
    };
    let local = timestamp.to_zoned_datetime(zone.clone());
    let date = local.strftime("%B %-d, %Y");
    format!("{} on {date}", clock_time(&local))
}

pub(crate) fn short_date(at: DateTime<Utc>, zone: &TimeZone) -> Option<String> {
    let timestamp = Timestamp::from_microsecond(at.timestamp_micros()).ok()?;
    Some(
        timestamp
            .to_zoned_datetime(zone.clone())
            .strftime("%b %-d")
            .to_string(),
    )
}

/// When a request began waiting: the time on the day the reminder fell due, else the weekday.
pub(crate) fn waiting_since(started: DateTime<Utc>, due: DateTime<Utc>, zone: &TimeZone) -> String {
    let (Ok(started_at), Ok(due_at)) = (
        Timestamp::from_second(started.timestamp()),
        Timestamp::from_second(due.timestamp()),
    ) else {
        return zoned_time(started, zone);
    };
    let started_local = started_at.to_zoned_datetime(zone.clone());
    if started_local.date() == due_at.to_zoned_datetime(zone.clone()).date() {
        clock_time(&started_local)
    } else {
        started_local.strftime("%A").to_string()
    }
}

/// The words after a wall time at `at`: "Berlin time", "UTC" or an offset such as "-05".
pub(crate) fn zone_name(at: DateTime<Utc>, zone: &TimeZone) -> Option<String> {
    let timestamp = Timestamp::from_second(at.timestamp()).ok()?;
    Some(local_zone_name(&timestamp.to_zoned_datetime(zone.clone())))
}

fn clock_time(local: &ZonedDateTime) -> String {
    format!("{} {}", local.strftime("%H:%M"), local_zone_name(local))
}

fn local_zone_name(local: &ZonedDateTime) -> String {
    let zone = local.time_zone();
    let place = zone
        .iana_name()
        .filter(|name| !name.starts_with("Etc/"))
        .and_then(|name| name.rsplit_once('/'))
        .map(|(_, city)| city.replace('_', " "));
    if let Some(place) = place {
        format!("{place} time")
    } else if local.offset() == Offset::UTC {
        "UTC".into()
    } else {
        local.strftime("%Z").to_string()
    }
}

pub(crate) async fn read_time_zones(
    directory: &dyn RecipientDirectory,
    accounts: &[Uuid],
) -> Result<HashMap<Uuid, TimeZone>> {
    if accounts.is_empty() {
        return Ok(HashMap::new());
    }
    let names = directory.time_zones(accounts).await?;
    accounts
        .iter()
        .map(|account| {
            let zone = require_time_zone(names.get(account).map(String::as_str))?;
            Ok((*account, zone))
        })
        .collect()
}

pub(crate) fn require_time_zone(name: Option<&str>) -> Result<TimeZone, HandlerFailure> {
    name.and_then(|name| TimeZone::get(name).ok())
        .ok_or(TIME_ZONE_UNAVAILABLE)
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::zoned_time;

    const WINTER: &str = "2026-12-04T09:02:00Z";
    const SUMMER: &str = "2026-07-04T02:02:00Z";

    #[test]
    fn zoned_time_names_local_time() {
        for (at, zone, expected) in [
            (
                WINTER,
                "Europe/Berlin",
                "10:02 Berlin time on December 4, 2026",
            ),
            (
                WINTER,
                "America/New_York",
                "04:02 New York time on December 4, 2026",
            ),
            (SUMMER, "Europe/Berlin", "04:02 Berlin time on July 4, 2026"),
            (
                SUMMER,
                "America/New_York",
                "22:02 New York time on July 3, 2026",
            ),
            (WINTER, "UTC", "09:02 UTC on December 4, 2026"),
            (WINTER, "GMT", "09:02 UTC on December 4, 2026"),
            (WINTER, "Etc/UTC", "09:02 UTC on December 4, 2026"),
            (WINTER, "Etc/GMT+5", "04:02 -05 on December 4, 2026"),
        ] {
            assert_eq!(
                zoned_time(at.parse().unwrap(), &TimeZone::get(zone).unwrap()),
                expected,
                "The notice must identify the local wall time on the event's date"
            );
        }
    }
}
