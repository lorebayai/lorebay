use chrono::{DateTime, Utc};
use jiff::Timestamp;
use jiff::tz::{Offset, TimeZone};

pub(crate) fn zoned_time(at: DateTime<Utc>, zone: &TimeZone) -> String {
    let Ok(timestamp) = Timestamp::from_second(at.timestamp()) else {
        return at.format("%H:%M UTC on %B %-d, %Y").to_string();
    };
    let local = timestamp.to_zoned_datetime(zone.clone());
    let place = zone
        .iana_name()
        .filter(|name| !name.starts_with("Etc/"))
        .and_then(|name| name.rsplit_once('/'))
        .map(|(_, city)| city.replace('_', " "));
    let time = local.strftime("%H:%M");
    let date = local.strftime("%B %-d, %Y");
    if let Some(place) = place {
        format!("{time} {place} time on {date}")
    } else if local.offset() == Offset::UTC {
        format!("{time} UTC on {date}")
    } else {
        let abbreviation = local.strftime("%Z");
        format!("{time} {abbreviation} on {date}")
    }
}

#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "Reader profiles will resolve their time zone when loading the render context"
    )
)]
pub(crate) fn zone_of(name: &str) -> TimeZone {
    TimeZone::get(name).unwrap_or(TimeZone::UTC)
}

#[cfg(test)]
mod tests {
    use super::{zone_of, zoned_time};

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
            (WINTER, "Unknown/Zone", "09:02 UTC on December 4, 2026"),
        ] {
            assert_eq!(
                zoned_time(at.parse().unwrap(), &zone_of(zone)),
                expected,
                "The notice must identify the local wall time on the event's date"
            );
        }
    }
}
