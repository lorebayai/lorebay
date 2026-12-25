use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, Utc};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use lorebay_core::HandlerFailure;
use lorebay_messages::{Locale, TimeStyle, Value, english_clock};
use uuid::Uuid;

use crate::RecipientDirectory;

pub(crate) const TIME_ZONE_UNAVAILABLE: HandlerFailure = HandlerFailure {
    code: "time_zone_unavailable",
    step: Some("time_zones"),
};

pub(crate) fn zoned_time(at: DateTime<Utc>, zone: &TimeZone) -> String {
    english(at, zone, TimeStyle::LongDateClock)
        .unwrap_or_else(|| format!("{} UTC on {}", english_clock(at), at.format("%B %-d, %Y")))
}

pub(crate) fn short_date(at: DateTime<Utc>, zone: &TimeZone) -> Option<String> {
    english(at, zone, TimeStyle::ShortDate)
}

/// When a request began waiting: the time on the day the reminder fell due, else the weekday.
pub(crate) fn waiting_since(started: DateTime<Utc>, due: DateTime<Utc>, zone: &TimeZone) -> String {
    let (Ok(started_at), Ok(due_at)) = (
        Timestamp::from_second(started.timestamp()),
        Timestamp::from_second(due.timestamp()),
    ) else {
        return zoned_time(started, zone);
    };
    let day = |at: Timestamp| at.to_zoned_datetime(zone.clone()).date();
    let style = if day(started_at) == day(due_at) {
        TimeStyle::Clock
    } else {
        TimeStyle::Weekday
    };
    english(started, zone, style).unwrap_or_else(|| zoned_time(started, zone))
}

/// The words after a wall time at `at`: "Berlin time", "UTC" or an offset such as "-05".
pub(crate) fn zone_name(at: DateTime<Utc>, zone: &TimeZone) -> Option<String> {
    english(at, zone, TimeStyle::Zone)
}

fn english(at: DateTime<Utc>, zone: &TimeZone, style: TimeStyle) -> Option<String> {
    let zone = Some(zone.clone());
    Value::Time { at, zone, style }.render(&Locale::ENGLISH)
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
                "10:02 AM Berlin time on December 4, 2026",
            ),
            (
                WINTER,
                "America/New_York",
                "4:02 AM New York time on December 4, 2026",
            ),
            (
                SUMMER,
                "Europe/Berlin",
                "4:02 AM Berlin time on July 4, 2026",
            ),
            (
                SUMMER,
                "America/New_York",
                "10:02 PM New York time on July 3, 2026",
            ),
            (WINTER, "UTC", "9:02 AM UTC on December 4, 2026"),
            (WINTER, "GMT", "9:02 AM UTC on December 4, 2026"),
            (WINTER, "Etc/UTC", "9:02 AM UTC on December 4, 2026"),
            (WINTER, "Etc/GMT+5", "4:02 AM -05 on December 4, 2026"),
        ] {
            assert_eq!(
                zoned_time(at.parse().unwrap(), &TimeZone::get(zone).unwrap()),
                expected,
                "The notice must identify the local wall time on the event's date"
            );
        }
    }
}
