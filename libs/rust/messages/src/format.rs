use std::fmt::Display;
use std::time::Duration;

use chrono::{DateTime, SecondsFormat, Timelike, Utc};
use icu_datetime::fieldsets::zone::ExemplarCity;
use icu_datetime::fieldsets::{E, MD, MDE, T, YMD};
use icu_datetime::input::{DateTime as IcuDateTime, Time, TimeZone as IcuTimeZone};
use icu_datetime::{DateTimeFormatter, NoCalendarFormatter};
use icu_decimal::DecimalFormatter;
use icu_decimal::input::Decimal;
use icu_list::ListFormatter;
use icu_locale::Locale as Tag;
use jiff::tz::{Offset, TimeZone};
use jiff::{Timestamp, ZonedDateTime};
use jiff_icu::ConvertFrom as _;

use crate::{Locale, Marks, Value, message, messages};

/// How a [`Value::Time`] reads. Each example is its English shape.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum TimeStyle {
    /// `10:02 AM Berlin time`
    Clock,
    /// `Dec 4, 2026`
    Date,
    /// `Dec 4, 9:02 AM UTC`
    DateClock,
    /// `Dec 4, 10:02 AM GMT+1`
    DateOffset,
    /// `Dec 4 10:02 AM GMT+1`
    DayOffset,
    /// `10:02 AM Berlin time on December 4, 2026`
    LongDateClock,
    /// `December 4`
    LongMonthDay,
    /// `10:02 AM GMT+1`
    Offset,
    /// `Dec 4`
    ShortDate,
    /// `2026-12-04T09:02:00.000Z`; in other languages a UTC date and time.
    Stamp,
    /// `10:02 AM`
    Time,
    /// `Friday`
    Weekday,
    /// `Friday, December 4`
    WeekdayLongDate,
    /// `Berlin time`
    Zone,
}

impl Value {
    /// The value's words alone in `locale`; `None` where it can't be formatted.
    pub fn render(&self, locale: &Locale) -> Option<String> {
        self.worded(*locale, Marks::Plain)
    }

    pub(crate) fn worded(&self, locale: Locale, marks: Marks) -> Option<String> {
        match self {
            Self::Count(count) => Some(count.to_string()),
            Self::Duration(length) => duration(*length, locale),
            Self::List(parts) => list(parts, locale, marks),
            Self::Message(message) => message.as_value(locale, marks),
            Self::Number(number) => grouped(*number, locale),
            Self::Quote(text) => Some(marks.quote(text)),
            Self::Size(bytes) => size(*bytes, locale),
            Self::Text(text) => Some(marks.name(text)),
            // A zone can be built under any name, so its words lose the private marks too.
            Self::Time { at, zone, style } => time(*at, zone.as_ref(), *style, locale)
                .map(|words| marks.unisolated().value(&words)),
        }
    }
}

// Units, not limits: any other value would word a size wrongly.
const KILOBYTE: u64 = 1_000;
const KIBIBYTE: u64 = 1 << 10;
const MEGABYTE: u64 = 1_000_000;
const MEBIBYTE: u64 = 1 << 20;
const GIGABYTE: u64 = 1_000_000_000;
const GIBIBYTE: u64 = 1 << 30;
const SECOND_MILLIS: u128 = 1_000;
const MINUTE_MILLIS: u128 = 60 * SECOND_MILLIS;
const HOUR_MILLIS: u128 = 60 * MINUTE_MILLIS;
const DAY_MILLIS: u128 = 24 * HOUR_MILLIS;

#[derive(Clone, Copy)]
enum DatePart {
    Long,
    LongMonthDay,
    Medium,
    MonthDay,
    Weekday,
    WeekdayLongDate,
}

enum ZoneName {
    City(String),
    /// `UTC`, an offset or an abbreviation, which no language rewords.
    Short(String),
}

/// English and the fixture language keep their shapes by hand, so ICU4X never changes their bytes.
fn by_hand(locale: Locale) -> bool {
    locale == Locale::ENGLISH || locale == Locale::FIXTURE
}

fn icu(locale: Locale) -> Option<Tag> {
    locale.as_str().parse().ok()
}

fn list(parts: &[Value], locale: Locale, marks: Marks) -> Option<String> {
    let parts = parts
        .iter()
        .map(|part| part.worded(locale, marks))
        .collect::<Option<Vec<_>>>()?;
    if !by_hand(locale) {
        let preferences = (&icu(locale)?).into();
        let formatter = ListFormatter::try_new_and(preferences, Default::default()).ok()?;
        return Some(formatter.format(parts.iter()).to_string());
    }
    Some(match parts.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    })
}

fn grouped(number: impl Display + Into<Decimal>, locale: Locale) -> Option<String> {
    if by_hand(locale) {
        return Some(thousands(&number.to_string()));
    }
    let preferences = (&icu(locale)?).into();
    let formatter = DecimalFormatter::try_new(preferences, Default::default()).ok()?;
    Some(formatter.format(&number.into()).to_string())
}

/// `-1234567` as `-1,234,567`.
fn thousands(number: &str) -> String {
    let digits = number.trim_start_matches('-');
    let mut words = number[..number.len() - digits.len()].to_owned();
    for (index, digit) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            words.push(',');
        }
        words.push(digit);
    }
    words
}

fn size(bytes: u64, locale: Locale) -> Option<String> {
    let whole = |unit: u64| bytes > 0 && bytes.is_multiple_of(unit);
    // English groups a count of bytes, never one of a larger unit.
    let count = |count: u64| {
        if by_hand(locale) {
            Some(count.to_string())
        } else {
            grouped(count, locale)
        }
    };
    // Largest first: the largest unit that divides a size words it.
    let unit = [GIBIBYTE, GIGABYTE, MEBIBYTE, MEGABYTE, KIBIBYTE, KILOBYTE]
        .into_iter()
        .find(|&unit| whole(unit));
    let count = match unit {
        Some(unit) => Value::Text(count(bytes / unit)?),
        None => Value::Text(grouped(bytes, locale)?),
    };
    let words = match unit {
        Some(GIBIBYTE) => message!(messages, "formats-gibibytes", count = count),
        Some(GIGABYTE) => message!(messages, "formats-gigabytes", count = count),
        Some(MEBIBYTE) => message!(messages, "formats-mebibytes", count = count),
        Some(MEGABYTE) => message!(messages, "formats-megabytes", count = count),
        Some(KIBIBYTE) => message!(messages, "formats-kibibytes", count = count),
        Some(_) => message!(messages, "formats-kilobytes", count = count),
        None => message!(messages, "formats-bytes", count = count),
    };
    words.render(&locale)
}

fn duration(length: Duration, locale: Locale) -> Option<String> {
    let millis = length.as_millis();
    let whole = |unit: u128| millis > 0 && millis.is_multiple_of(unit);
    // A single day reads as 24 hours, as configuration writes it.
    let size = if millis > DAY_MILLIS && whole(DAY_MILLIS) {
        DAY_MILLIS
    } else if whole(HOUR_MILLIS) {
        HOUR_MILLIS
    } else if whole(MINUTE_MILLIS) {
        MINUTE_MILLIS
    } else if whole(SECOND_MILLIS) || millis == 0 {
        SECOND_MILLIS
    } else {
        1
    };
    let count = i64::try_from(millis / size).ok()?;
    let number = Value::Text(grouped(count, locale)?);
    let count = Value::Count(count);
    let words = match size {
        DAY_MILLIS => message!(messages, "formats-days", count = count, number = number),
        HOUR_MILLIS => message!(messages, "formats-hours", count = count, number = number),
        MINUTE_MILLIS => message!(messages, "formats-minutes", count = count, number = number),
        SECOND_MILLIS => message!(messages, "formats-seconds", count = count, number = number),
        _ => message!(
            messages,
            "formats-milliseconds",
            count = count,
            number = number
        ),
    };
    words.render(&locale)
}

fn time(
    at: DateTime<Utc>,
    zone: Option<&TimeZone>,
    style: TimeStyle,
    locale: Locale,
) -> Option<String> {
    if style == TimeStyle::Stamp && by_hand(locale) {
        return Some(at.to_rfc3339_opts(SecondsFormat::Millis, true));
    }
    let zone = zone.filter(|_| style != TimeStyle::Stamp);
    let local = Timestamp::from_microsecond(at.timestamp_micros())
        .ok()?
        .to_zoned_datetime(zone.cloned().unwrap_or(TimeZone::UTC));
    match style {
        TimeStyle::Clock => clock(&local, locale),
        TimeStyle::Date => date(&local, DatePart::Medium, locale),
        TimeStyle::DateClock | TimeStyle::DateOffset | TimeStyle::DayOffset => {
            let date = date(&local, DatePart::MonthDay, locale)?;
            let clock = if style == TimeStyle::DateClock {
                clock(&local, locale)?
            } else {
                offset_clock(&local, locale)?
            };
            if style == TimeStyle::DayOffset {
                return Some(format!("{date} {clock}"));
            }
            let day = Value::Text(date);
            let clock = Value::Text(clock);
            message!(messages, "formats-date-clock", date = day, clock = clock).render(&locale)
        }
        TimeStyle::LongDateClock | TimeStyle::Stamp => {
            let day = Value::Text(date(&local, DatePart::Long, locale)?);
            let clock = Value::Text(clock(&local, locale)?);
            message!(messages, "formats-clock-on-date", clock = clock, date = day).render(&locale)
        }
        TimeStyle::LongMonthDay => date(&local, DatePart::LongMonthDay, locale),
        TimeStyle::Offset => offset_clock(&local, locale),
        TimeStyle::ShortDate => date(&local, DatePart::MonthDay, locale),
        TimeStyle::Time => clock_words(&local, locale),
        TimeStyle::Weekday => date(&local, DatePart::Weekday, locale),
        TimeStyle::WeekdayLongDate => date(&local, DatePart::WeekdayLongDate, locale),
        TimeStyle::Zone => match zone_name(&local, locale)? {
            ZoneName::City(city) => {
                let city = Value::Text(city);
                message!(messages, "formats-city-zone", city = city).render(&locale)
            }
            ZoneName::Short(zone) => Some(zone),
        },
    }
}

fn date(local: &ZonedDateTime, part: DatePart, locale: Locale) -> Option<String> {
    if by_hand(locale) {
        let shape = match part {
            DatePart::Long => "%B %-d, %Y",
            DatePart::LongMonthDay => "%B %-d",
            DatePart::Medium => "%b %-d, %Y",
            DatePart::MonthDay => "%b %-d",
            DatePart::Weekday => "%A",
            DatePart::WeekdayLongDate => "%A, %B %-d",
        };
        return Some(local.strftime(shape).to_string());
    }
    let preferences = (&icu(locale)?).into();
    let day = IcuDateTime::convert_from(local.datetime());
    Some(match part {
        DatePart::Long => DateTimeFormatter::try_new(preferences, YMD::long())
            .ok()?
            .format(&day)
            .to_string(),
        DatePart::LongMonthDay => DateTimeFormatter::try_new(preferences, MD::long())
            .ok()?
            .format(&day)
            .to_string(),
        DatePart::Medium => DateTimeFormatter::try_new(preferences, YMD::medium())
            .ok()?
            .format(&day)
            .to_string(),
        DatePart::MonthDay => DateTimeFormatter::try_new(preferences, MD::medium())
            .ok()?
            .format(&day)
            .to_string(),
        DatePart::Weekday => DateTimeFormatter::try_new(preferences, E::long())
            .ok()?
            .format(&day)
            .to_string(),
        DatePart::WeekdayLongDate => DateTimeFormatter::try_new(preferences, MDE::long())
            .ok()?
            .format(&day)
            .to_string(),
    })
}

/// Rounds `at` up to the next whole minute so a "try again at" clock time is never too early.
pub fn ceil_minute(at: DateTime<Utc>) -> DateTime<Utc> {
    let millis = at.timestamp_millis();
    let rem = millis.rem_euclid(60_000);
    if rem == 0 {
        at
    } else {
        DateTime::from_timestamp_millis(millis + (60_000 - rem)).unwrap_or(at)
    }
}

/// A time of day in English 12-hour shape, such as `7:37 PM` or `12:05 AM`.
pub fn english_clock(at: impl Timelike) -> String {
    let (is_pm, hour) = at.hour12();
    let period = if is_pm { "PM" } else { "AM" };
    format!("{hour}:{:02} {period}", at.minute())
}

/// Words an agent's time in English using an offset style.
pub fn agent_time(at: DateTime<Utc>, zone: &TimeZone, style: TimeStyle) -> String {
    let utc_shape = match style {
        TimeStyle::DateOffset => "%b %-d, %-I:%M %p UTC",
        TimeStyle::DayOffset => "%b %-d %-I:%M %p UTC",
        _ => "%-I:%M %p UTC",
    };
    time(at, Some(zone), style, Locale::ENGLISH).unwrap_or_else(|| at.format(utc_shape).to_string())
}

fn offset_clock(local: &ZonedDateTime, locale: Locale) -> Option<String> {
    let time = Value::Text(clock_words(local, locale)?);
    let zone = Value::Text(offset_label(local));
    message!(messages, "formats-zoned-time", time = time, zone = zone).render(&locale)
}

fn offset_label(local: &ZonedDateTime) -> String {
    let seconds = local.offset().seconds();
    if seconds == 0 {
        return match local.time_zone().iana_name() {
            None | Some("UTC" | "Etc/UTC") => "UTC".to_owned(),
            _ => "GMT".to_owned(),
        };
    }
    let sign = if seconds < 0 { '-' } else { '+' };
    let hours = seconds.abs() / 3600;
    let minutes = seconds.abs() / 60 % 60;
    if minutes == 0 {
        format!("GMT{sign}{hours}")
    } else {
        format!("GMT{sign}{hours}:{minutes:02}")
    }
}

fn clock_words(local: &ZonedDateTime, locale: Locale) -> Option<String> {
    if by_hand(locale) {
        return Some(local.strftime("%-I:%M %p").to_string());
    }
    let preferences = (&icu(locale)?).into();
    let formatter = NoCalendarFormatter::try_new(preferences, T::hm()).ok()?;
    Some(
        formatter
            .format(&Time::convert_from(local.time()))
            .to_string(),
    )
}

/// A wall time with its zone, such as `10:02 AM Berlin time`, `9:02 AM UTC` or `4:02 AM -05`.
fn clock(local: &ZonedDateTime, locale: Locale) -> Option<String> {
    let time = Value::Text(clock_words(local, locale)?);
    let words = match zone_name(local, locale)? {
        ZoneName::City(city) => {
            let city = Value::Text(city);
            message!(messages, "formats-city-time", time = time, city = city)
        }
        ZoneName::Short(zone) => {
            let zone = Value::Text(zone);
            message!(messages, "formats-zoned-time", time = time, zone = zone)
        }
    };
    words.render(&locale)
}

fn zone_name(local: &ZonedDateTime, locale: Locale) -> Option<ZoneName> {
    let zone = local.time_zone();
    let city = zone
        .iana_name()
        .filter(|name| !name.starts_with("Etc/"))
        .and_then(|name| name.rsplit_once('/'))
        .map(|(_, city)| city.replace('_', " "));
    let Some(city) = city else {
        let short = if local.offset() == Offset::UTC {
            "UTC".to_owned()
        } else {
            local.strftime("%Z").to_string()
        };
        return Some(ZoneName::Short(short));
    };
    if by_hand(locale) {
        return Some(ZoneName::City(city));
    }
    let id = IcuTimeZone::convert_from(zone);
    // A zone newer than ICU4X's data keeps its English city rather than "unknown location".
    if id == IcuTimeZone::UNKNOWN {
        return Some(ZoneName::City(city));
    }
    let preferences = (&icu(locale)?).into();
    let formatter = NoCalendarFormatter::try_new(preferences, ExemplarCity).ok()?;
    Some(ZoneName::City(
        formatter.format(&id.without_offset()).to_string(),
    ))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use jiff::tz::TimeZone;

    use super::{TimeStyle, ceil_minute};
    use crate::{Locale, Value};
    use chrono::SecondsFormat;

    const CHINESE: Locale = Locale("zh-CN");

    fn friday_morning(zone: Option<&str>, style: TimeStyle) -> Value {
        Value::Time {
            at: "2026-12-04T09:02:00Z".parse().unwrap(),
            zone: zone.map(|name| TimeZone::get(name).unwrap()),
            style,
        }
    }

    #[test]
    fn time_styles_keep_english_shapes() {
        let berlin = Some("Europe/Berlin");
        for (zone, style, expected) in [
            (berlin, TimeStyle::Clock, "10:02 AM Berlin time"),
            (berlin, TimeStyle::Date, "Dec 4, 2026"),
            (berlin, TimeStyle::DateClock, "Dec 4, 10:02 AM Berlin time"),
            (
                berlin,
                TimeStyle::LongDateClock,
                "10:02 AM Berlin time on December 4, 2026",
            ),
            (berlin, TimeStyle::LongMonthDay, "December 4"),
            (berlin, TimeStyle::ShortDate, "Dec 4"),
            (berlin, TimeStyle::Stamp, "2026-12-04T09:02:00.000Z"),
            (berlin, TimeStyle::Time, "10:02 AM"),
            (berlin, TimeStyle::Weekday, "Friday"),
            (berlin, TimeStyle::WeekdayLongDate, "Friday, December 4"),
            (berlin, TimeStyle::Zone, "Berlin time"),
            (None, TimeStyle::DateClock, "Dec 4, 9:02 AM UTC"),
            (Some("UTC"), TimeStyle::Clock, "9:02 AM UTC"),
            (Some("Etc/GMT+5"), TimeStyle::Clock, "4:02 AM -05"),
            (Some("Etc/GMT+5"), TimeStyle::Zone, "-05"),
        ] {
            let words = friday_morning(zone, style).render(&Locale::ENGLISH);
            assert_eq!(words.as_deref(), Some(expected), "{zone:?} {style:?}");
        }
        assert_eq!(
            ceil_minute("2026-12-04T09:02:00.000Z".parse().unwrap())
                .to_rfc3339_opts(SecondsFormat::Millis, true),
            "2026-12-04T09:02:00.000Z"
        );
        assert_eq!(
            ceil_minute("2026-12-04T09:02:00.001Z".parse().unwrap())
                .to_rfc3339_opts(SecondsFormat::Millis, true),
            "2026-12-04T09:03:00.000Z"
        );
    }

    #[test]
    fn time_styles_follow_locale() {
        let berlin = Some("Europe/Berlin");
        // The joins stay English until `zh-CN` has its formats.
        for (zone, style, expected) in [
            (berlin, TimeStyle::Clock, "10:02 柏林 time"),
            (berlin, TimeStyle::Date, "2026年12月4日"),
            (berlin, TimeStyle::DateClock, "12月4日, 10:02 柏林 time"),
            (
                berlin,
                TimeStyle::LongDateClock,
                "10:02 柏林 time on 2026年12月4日",
            ),
            (berlin, TimeStyle::LongMonthDay, "12月4日"),
            (berlin, TimeStyle::ShortDate, "12月4日"),
            (berlin, TimeStyle::Stamp, "09:02 UTC on 2026年12月4日"),
            (berlin, TimeStyle::Time, "10:02"),
            (berlin, TimeStyle::Weekday, "星期五"),
            (berlin, TimeStyle::WeekdayLongDate, "12月4日星期五"),
            (berlin, TimeStyle::Zone, "柏林 time"),
            (None, TimeStyle::DateClock, "12月4日, 09:02 UTC"),
            (Some("UTC"), TimeStyle::Clock, "09:02 UTC"),
            (Some("Etc/GMT+5"), TimeStyle::Clock, "04:02 -05"),
            (Some("Etc/GMT+5"), TimeStyle::Zone, "-05"),
        ] {
            let words = friday_morning(zone, style).render(&CHINESE);
            assert_eq!(words.as_deref(), Some(expected), "{zone:?} {style:?}");
        }
    }

    fn days(count: u64) -> Value {
        Value::Duration(Duration::from_secs(count * 86_400))
    }

    #[test]
    fn sizes_and_lists_follow_locale() {
        let names = Value::List(
            ["Ana", "Bo", "Cy"]
                .map(|name| Value::Text(name.into()))
                .into(),
        );
        for (locale, value, expected) in [
            (Locale::ENGLISH, Value::Size(64_000), "64 KB"),
            (Locale::ENGLISH, Value::Size(10_485_760), "10 MiB"),
            (Locale::ENGLISH, Value::Size(10_000_000), "10 MB"),
            (Locale::ENGLISH, Value::Size(5 << 30), "5 GiB"),
            (Locale::ENGLISH, Value::Size(1_234), "1,234 bytes"),
            (Locale::ENGLISH, days(90), "90 days"),
            (Locale::ENGLISH, days(1), "24 hours"),
            (
                Locale::ENGLISH,
                Value::Duration(Duration::from_millis(2_500)),
                "2,500 milliseconds",
            ),
            (Locale::ENGLISH, Value::Number(-1_234_567), "-1,234,567"),
            (Locale::ENGLISH, names.clone(), "Ana, Bo and Cy"),
            (CHINESE, Value::Size(64_000), "64 KB"),
            (CHINESE, Value::Size(10_485_760), "10 MiB"),
            (CHINESE, Value::Size(1_234), "1,234 bytes"),
            (CHINESE, Value::Number(-1_234_567), "-1,234,567"),
            (CHINESE, names, "Ana、Bo和Cy"),
        ] {
            let words = value.render(&locale);
            assert_eq!(words.as_deref(), Some(expected), "{locale:?}");
        }
    }
}
