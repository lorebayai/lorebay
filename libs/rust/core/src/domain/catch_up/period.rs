use chrono::{DateTime, Utc};
use jiff::civil::{Date, Weekday};
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan, ZonedDateTime};
use typed_builder::TypedBuilder;

/// Weeks start on Monday; changing this changes what `this_week` and `last_week` mean.
pub const WEEK_STARTS_ON: Weekday = Weekday::Monday;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FeedPeriod {
    LastMonth,
    LastWeek,
    SinceDate(Date),
    ThisMonth,
    ThisWeek,
    Today,
    Weekday(Weekday),
    Yesterday,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum FeedPeriodError {
    #[error("Give a date that isn't in the future.")]
    FutureDate,
    #[error(
        "Give today, yesterday, this_week, last_week, this_month, last_month, a weekday or a date such as 2026-12-01."
    )]
    Invalid,
}

#[derive(Clone, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct FeedPeriodRange {
    /// Inclusive lower bound in UTC for querying.
    pub start: DateTime<Utc>,
    /// Exclusive upper bound in UTC for querying (fixed calendar end for running periods).
    pub end: DateTime<Utc>,
    /// Local formatted start timestamp shown in tool output.
    pub from: String,
    /// Local formatted upper timestamp shown in tool output (`min(end, now)`).
    pub to: String,
    /// IANA zone name used, or `"UTC"` when none was set or recognized.
    pub time_zone: String,
}

impl FeedPeriod {
    pub fn parse(input: &str) -> Result<Self, FeedPeriodError> {
        let value = input.trim().to_ascii_lowercase();
        match value.as_str() {
            "today" => Ok(Self::Today),
            "yesterday" => Ok(Self::Yesterday),
            "this_week" => Ok(Self::ThisWeek),
            "last_week" => Ok(Self::LastWeek),
            "this_month" => Ok(Self::ThisMonth),
            "last_month" => Ok(Self::LastMonth),
            "monday" => Ok(Self::Weekday(Weekday::Monday)),
            "tuesday" => Ok(Self::Weekday(Weekday::Tuesday)),
            "wednesday" => Ok(Self::Weekday(Weekday::Wednesday)),
            "thursday" => Ok(Self::Weekday(Weekday::Thursday)),
            "friday" => Ok(Self::Weekday(Weekday::Friday)),
            "saturday" => Ok(Self::Weekday(Weekday::Saturday)),
            "sunday" => Ok(Self::Weekday(Weekday::Sunday)),
            _ => value
                .parse::<Date>()
                .map(Self::SinceDate)
                .map_err(|_| FeedPeriodError::Invalid),
        }
    }

    /// Resolves this period into half-open UTC bounds `[start, end)` and display strings.
    pub fn range(
        self,
        now: DateTime<Utc>,
        time_zone: Option<&str>,
    ) -> Result<FeedPeriodRange, FeedPeriodError> {
        let (zone, zone_name) = resolve_zone(time_zone);
        let now_zoned = Timestamp::from_millisecond(now.timestamp_millis())
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(zone.clone());
        let today = now_zoned.date();
        let (start_date, end_date) = period_dates(self, today)?;
        let start_zoned = day_start(start_date, &zone)?;
        let end_zoned = day_start(end_date, &zone)?;
        let start = to_utc(&start_zoned);
        let end = to_utc(&end_zoned);
        let shown_end = if end_zoned.timestamp() < now_zoned.timestamp() {
            end_zoned
        } else {
            now_zoned
        };
        Ok(FeedPeriodRange {
            start,
            end,
            from: format_zoned(&start_zoned),
            to: format_zoned(&shown_end),
            time_zone: zone_name,
        })
    }

    /// Formats a UTC timestamp in the person's time zone (falling back to UTC).
    pub fn format_local(time: DateTime<Utc>, time_zone: Option<&str>) -> String {
        let (zone, _) = resolve_zone(time_zone);
        let zoned = Timestamp::from_millisecond(time.timestamp_millis())
            .unwrap_or(Timestamp::UNIX_EPOCH)
            .to_zoned_datetime(zone);
        format_zoned(&zoned)
    }

    /// Formats an RFC 3339 timestamp string in the person's time zone (falling back to UTC).
    pub fn format_rfc3339_local(value: &str, time_zone: Option<&str>) -> String {
        DateTime::parse_from_rfc3339(value)
            .map(|parsed| Self::format_local(parsed.with_timezone(&Utc), time_zone))
            .unwrap_or_else(|_| value.to_owned())
    }
}

fn resolve_zone(time_zone: Option<&str>) -> (TimeZone, String) {
    if let Some(name) = time_zone
        && let Ok(zone) = TimeZone::get(name)
    {
        let label = zone.iana_name().unwrap_or(name).to_owned();
        return (zone, label);
    }
    (TimeZone::UTC, "UTC".to_owned())
}

fn period_dates(period: FeedPeriod, today: Date) -> Result<(Date, Date), FeedPeriodError> {
    let shift = |date: Date, days: i64| date.checked_add(days.days()).unwrap_or(date);
    let week_start = |date: Date| {
        let back = i64::from(date.weekday().to_monday_zero_offset())
            - i64::from(WEEK_STARTS_ON.to_monday_zero_offset());
        shift(date, -back.rem_euclid(7))
    };
    let month_start = |date: Date| Date::new(date.year(), date.month(), 1).unwrap_or(date);
    let next_month_start = |date: Date| {
        let (year, month) = if date.month() == 12 {
            (date.year() + 1, 1)
        } else {
            (date.year(), date.month() + 1)
        };
        Date::new(year, month, 1).unwrap_or(date)
    };
    let prev_month_start = |date: Date| {
        let (year, month) = if date.month() == 1 {
            (date.year() - 1, 12)
        } else {
            (date.year(), date.month() - 1)
        };
        Date::new(year, month, 1).unwrap_or(date)
    };
    Ok(match period {
        FeedPeriod::Today => (today, shift(today, 1)),
        FeedPeriod::Yesterday => (shift(today, -1), today),
        FeedPeriod::ThisWeek => {
            let start = week_start(today);
            (start, shift(start, 7))
        }
        FeedPeriod::LastWeek => {
            let end = week_start(today);
            (shift(end, -7), end)
        }
        FeedPeriod::ThisMonth => (month_start(today), next_month_start(today)),
        FeedPeriod::LastMonth => (prev_month_start(today), month_start(today)),
        FeedPeriod::Weekday(target) => {
            let diff = i64::from(today.weekday().to_monday_zero_offset())
                - i64::from(target.to_monday_zero_offset());
            let days_ago = if diff <= 0 { diff + 7 } else { diff };
            (shift(today, -days_ago), shift(today, 1))
        }
        FeedPeriod::SinceDate(date) => {
            if date > today {
                return Err(FeedPeriodError::FutureDate);
            }
            (date, shift(today, 1))
        }
    })
}

fn day_start(date: Date, zone: &TimeZone) -> Result<ZonedDateTime, FeedPeriodError> {
    date.to_zoned_datetime(zone.clone())
        .map_err(|_| FeedPeriodError::Invalid)
}

fn to_utc(zoned: &ZonedDateTime) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(zoned.timestamp().as_millisecond())
        .unwrap_or(DateTime::UNIX_EPOCH)
}

fn format_zoned(zoned: &ZonedDateTime) -> String {
    let offset = zoned.offset().seconds();
    let sign = if offset < 0 { '-' } else { '+' };
    let abs = offset.abs();
    let hours = abs / 3600;
    let minutes = (abs % 3600) / 60;
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}{sign}{hours:02}:{minutes:02}",
        zoned.year(),
        zoned.month(),
        zoned.day(),
        zoned.hour(),
        zoned.minute(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(value: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(value)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn parses_every_supported_period_word_and_date() {
        let cases = [
            ("today", FeedPeriod::Today),
            ("Yesterday", FeedPeriod::Yesterday),
            ("this_week", FeedPeriod::ThisWeek),
            ("last_week", FeedPeriod::LastWeek),
            ("this_month", FeedPeriod::ThisMonth),
            ("last_month", FeedPeriod::LastMonth),
            ("monday", FeedPeriod::Weekday(Weekday::Monday)),
            ("SUNDAY", FeedPeriod::Weekday(Weekday::Sunday)),
            (
                "2026-12-01",
                FeedPeriod::SinceDate(Date::constant(2026, 12, 1)),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(FeedPeriod::parse(input), Ok(expected));
        }
        assert_eq!(
            FeedPeriod::parse("next_week"),
            Err(FeedPeriodError::Invalid)
        );
        assert_eq!(
            FeedPeriod::parse("2026-13-01"),
            Err(FeedPeriodError::Invalid)
        );
    }

    #[test]
    fn resolves_named_periods_and_weekday_on_same_day() {
        // Monday 2026-12-21 15:10+01:00 in Europe/Berlin.
        let now = utc("2026-12-21T14:10:00Z");
        let berlin = Some("Europe/Berlin");
        let end_now = "2026-12-21T15:10+01:00";
        let today_end = "2026-12-20T23:00:00Z";
        let next_day = "2026-12-21T23:00:00Z";
        let cases = [
            (
                FeedPeriod::Today,
                today_end,
                next_day,
                "2026-12-21T00:00+01:00",
                end_now,
            ),
            (
                FeedPeriod::Yesterday,
                "2026-12-19T23:00:00Z",
                today_end,
                "2026-12-20T00:00+01:00",
                "2026-12-21T00:00+01:00",
            ),
            (
                FeedPeriod::ThisWeek,
                today_end,
                "2026-12-27T23:00:00Z",
                "2026-12-21T00:00+01:00",
                end_now,
            ),
            (
                FeedPeriod::LastWeek,
                "2026-12-13T23:00:00Z",
                today_end,
                "2026-12-14T00:00+01:00",
                "2026-12-21T00:00+01:00",
            ),
            (
                FeedPeriod::ThisMonth,
                "2026-11-30T23:00:00Z",
                "2026-12-31T23:00:00Z",
                "2026-12-01T00:00+01:00",
                end_now,
            ),
            (
                FeedPeriod::LastMonth,
                "2026-10-31T23:00:00Z",
                "2026-11-30T23:00:00Z",
                "2026-11-01T00:00+01:00",
                "2026-12-01T00:00+01:00",
            ),
            // Asked on Monday, "monday" reaches back to last Monday.
            (
                FeedPeriod::Weekday(Weekday::Monday),
                "2026-12-13T23:00:00Z",
                next_day,
                "2026-12-14T00:00+01:00",
                end_now,
            ),
            (
                FeedPeriod::SinceDate(Date::constant(2026, 12, 1)),
                "2026-11-30T23:00:00Z",
                next_day,
                "2026-12-01T00:00+01:00",
                end_now,
            ),
        ];
        for (period, start, end, from, to) in cases {
            let range = period.range(now, berlin).unwrap();
            assert_eq!(
                (range.start, range.end),
                (utc(start), utc(end)),
                "{period:?}"
            );
            assert_eq!(
                (range.from.as_str(), range.to.as_str()),
                (from, to),
                "{period:?}"
            );
            assert_eq!(range.time_zone, "Europe/Berlin");
        }
    }

    #[test]
    fn uses_local_midnight_across_clock_change_and_falls_back_to_utc() {
        // Europe/Berlin springs forward on 2026-03-29 (02:00 -> 03:00), so yesterday is 23h long.
        let now = utc("2026-03-30T10:00:00Z");
        let yesterday = FeedPeriod::Yesterday
            .range(now, Some("Europe/Berlin"))
            .unwrap();
        assert_eq!(yesterday.start, utc("2026-03-28T23:00:00Z"));
        assert_eq!(yesterday.end, utc("2026-03-29T22:00:00Z"));
        assert_eq!(yesterday.from, "2026-03-29T00:00+01:00");
        assert_eq!(yesterday.to, "2026-03-30T00:00+02:00");

        let unknown = FeedPeriod::Today.range(now, Some("No/Such_Zone")).unwrap();
        assert_eq!(unknown.time_zone, "UTC");
        assert_eq!(unknown.start, utc("2026-03-30T00:00:00Z"));
        assert_eq!(unknown.end, utc("2026-03-31T00:00:00Z"));

        let missing = FeedPeriod::Today.range(now, None).unwrap();
        assert_eq!(missing.time_zone, "UTC");

        let future = FeedPeriod::SinceDate(Date::constant(2026, 3, 31)).range(now, None);
        assert_eq!(future, Err(FeedPeriodError::FutureDate));
    }
}
