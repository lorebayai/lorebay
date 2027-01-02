use std::collections::HashMap;

use anyhow::Result;
use chrono::{DateTime, TimeDelta, Utc};
use jiff::Timestamp;
use jiff::civil::time;
use jiff::tz::TimeZone;
use lorebay_core::HandlerFailure;
use lorebay_messages::{TimeStyle, Value};
use uuid::Uuid;

use crate::RecipientDirectory;

pub(crate) const TIME_ZONE_UNAVAILABLE: HandlerFailure = HandlerFailure {
    code: "time_zone_unavailable",
    step: Some("time_zones"),
};

pub(crate) fn zoned_time(at: DateTime<Utc>, zone: &TimeZone) -> Value {
    time_in(at, zone, TimeStyle::LongDateClock)
}

pub(crate) fn short_date(at: DateTime<Utc>, zone: &TimeZone) -> Value {
    time_in(at, zone, TimeStyle::ShortDate)
}

pub(crate) fn long_month_day(at: DateTime<Utc>, zone: &TimeZone) -> Value {
    time_in(at, zone, TimeStyle::LongMonthDay)
}

pub(crate) fn weekday_long_date(at: DateTime<Utc>, zone: &TimeZone) -> Value {
    time_in(at, zone, TimeStyle::WeekdayLongDate)
}

/// The calendar day before `at` in `zone`, as a UTC instant for formatting that day's date.
pub(crate) fn previous_day(at: DateTime<Utc>, zone: &TimeZone) -> DateTime<Utc> {
    let Ok(stamp) = Timestamp::from_second(at.timestamp()) else {
        return at - TimeDelta::days(1);
    };
    let zoned = stamp.to_zoned_datetime(zone.clone());
    let Ok(prev) = zoned.date().yesterday() else {
        return at - TimeDelta::days(1);
    };
    let Ok(midday) = zone.to_timestamp(prev.to_datetime(time(12, 0, 0, 0))) else {
        return at - TimeDelta::days(1);
    };
    DateTime::from_timestamp(midday.as_second(), 0).unwrap_or(at)
}

pub(crate) fn same_day(first: DateTime<Utc>, second: DateTime<Utc>, zone: &TimeZone) -> bool {
    let date = |at: DateTime<Utc>| {
        let at = Timestamp::from_second(at.timestamp()).ok()?;
        Some(at.to_zoned_datetime(zone.clone()).date())
    };
    date(first) == date(second)
}

/// When a request began waiting: the time on the day the reminder fell due, else the weekday.
pub(crate) fn waiting_since(started: DateTime<Utc>, due: DateTime<Utc>, zone: &TimeZone) -> Value {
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
    time_in(started, zone, style)
}

pub(crate) fn time_in(at: DateTime<Utc>, zone: &TimeZone, style: TimeStyle) -> Value {
    let zone = Some(zone.clone());
    Value::Time { at, zone, style }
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
    use lorebay_messages::Locale;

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
                zoned_time(at.parse().unwrap(), &TimeZone::get(zone).unwrap())
                    .render(&Locale::ENGLISH)
                    .unwrap(),
                expected,
                "The notice must identify the local wall time on the event's date"
            );
        }
    }
}
