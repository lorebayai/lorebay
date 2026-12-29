use std::fmt::{self, Display, Formatter};
use std::ops::{RangeBounds, RangeInclusive};
use std::time::Duration;

use serde::de::{Error as DeError, Visitor};
use serde::{Deserialize, Deserializer, Serialize};

use crate::checks::{Checked, Group, Written, sealed};

/// The range of a duration that has none of its own, `1s` to `3650d`.
pub const DURATION_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3650 * 86_400);
/// The longest time anything is kept; a longer setting keeps it this long.
// A cutoff further back falls before the dates the databases and `chrono` can compare.
pub const LONGEST_KEPT: Duration = Duration::from_secs(1_000 * 365 * 86_400);

/// A non-negative or signed integer as written; `Group::count_text` checks it so overflow reports alongside other problems.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CountText(String);

impl CountText {
    /// Returns the written integer text.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl From<&str> for CountText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl From<i64> for CountText {
    fn from(value: i64) -> Self {
        Self(value.to_string())
    }
}

impl From<u64> for CountText {
    fn from(value: u64) -> Self {
        Self(value.to_string())
    }
}

impl<'de> Deserialize<'de> for CountText {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct CountVisitor;

        impl Visitor<'_> for CountVisitor {
            type Value = CountText;

            fn expecting(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
                formatter.write_str("a whole number")
            }

            fn visit_i64<E: DeError>(self, value: i64) -> Result<Self::Value, E> {
                Ok(CountText(value.to_string()))
            }

            fn visit_u64<E: DeError>(self, value: u64) -> Result<Self::Value, E> {
                Ok(CountText(value.to_string()))
            }

            fn visit_i128<E: DeError>(self, value: i128) -> Result<Self::Value, E> {
                Ok(CountText(value.to_string()))
            }

            fn visit_u128<E: DeError>(self, value: u128) -> Result<Self::Value, E> {
                Ok(CountText(value.to_string()))
            }

            fn visit_str<E: DeError>(self, value: &str) -> Result<Self::Value, E> {
                Ok(CountText(value.to_owned()))
            }

            fn visit_f64<E: DeError>(self, _value: f64) -> Result<Self::Value, E> {
                // Keep floats invalid (even `1.0` formats without a decimal point) without aborting combined checks.
                Ok(CountText(".".to_owned()))
            }
        }

        deserializer.deserialize_any(CountVisitor)
    }
}

/// A duration as written: a whole number with `ms`, `s`, `m`, `h` or `d`; `Group::duration` reads it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(transparent)]
pub struct DurationText(String);

/// A size as written: a whole number with `B`, `KB`, `KiB`, `MB`, `MiB`, `GB` or `GiB`; `Group::size` reads it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq)]
#[serde(transparent)]
pub struct SizeText(String);

impl From<&str> for DurationText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl From<&str> for SizeText {
    fn from(text: &str) -> Self {
        Self(text.to_owned())
    }
}

impl Group<'_> {
    /// Checks a written duration against `allowed`, returning `default` when unset, unreadable or out of range.
    pub fn duration(
        &mut self,
        key: &str,
        written: Option<&DurationText>,
        default: Duration,
        allowed: impl RangeBounds<Duration>,
    ) -> Checked<Duration> {
        let written = written.map(|DurationText(text)| Written {
            value: parse(text, &DURATION_UNITS).map(|millis| Span(Duration::from_millis(millis))),
            text: text.clone(),
            quoted: true,
        });
        let allowed = (
            allowed.start_bound().cloned().map(Span),
            allowed.end_bound().cloned().map(Span),
        );
        self.number(key, written, Span(default), allowed)
            .map(|span| span.0)
    }

    /// Checks a written size against `allowed` in bytes, returning `default` when unset, unreadable or out of range.
    pub fn size(
        &mut self,
        key: &str,
        written: Option<&SizeText>,
        default: u64,
        allowed: impl RangeBounds<u64>,
    ) -> Checked<u64> {
        let written = written.map(|SizeText(text)| Written {
            value: parse(text, &SIZE_UNITS).map(Bytes),
            text: text.clone(),
            quoted: true,
        });
        let allowed = (
            allowed.start_bound().cloned().map(Bytes),
            allowed.end_bound().cloned().map(Bytes),
        );
        self.number(key, written, Bytes(default), allowed)
            .map(|bytes| bytes.0)
    }

    /// Refuses a duration that isn't a whole number of seconds; no later rule judges by it. The
    /// message names the nearest one that stays below each of `below`, and above each of `above`
    /// that the written one is above.
    pub fn whole_seconds(
        &mut self,
        number: &mut Checked<Duration>,
        above: &[&Checked<Duration>],
        below: &[&Checked<Duration>],
    ) {
        let value = number.value;
        if value.subsec_nanos() == 0 {
            return;
        }
        let mut seconds = value.as_secs() + u64::from(value.subsec_millis() > 500);
        for floor in above.iter().filter(|it| !it.failed && it.value < value) {
            seconds = seconds.max(floor.value.as_secs() + 1);
        }
        for ceiling in below.iter().filter(|it| !it.failed) {
            let under = ceiling.value.saturating_sub(Duration::from_nanos(1));
            seconds = seconds.min(under.as_secs());
        }
        let named = format_duration(Duration::from_secs(seconds));
        self.refuse_number(number, format!("whole seconds, such as {named}"), &[]);
        number.failed = true;
    }

    /// Refuses a size that isn't a whole number of KiB; no later rule judges by it. The message
    /// names the nearest one, at most `most` bytes if the written size is.
    pub fn whole_kib(&mut self, number: &mut Checked<u64>, most: u64) {
        let value = number.value;
        let rest = value % 1024;
        if rest == 0 {
            return;
        }
        let down = value - rest;
        let up = rest > 512 && (value > most || down + 1024 <= most);
        let named = format_size(if up { down + 1024 } else { down });
        self.refuse_number(number, format!("whole KiB, such as {named}"), &[]);
        number.failed = true;
    }
}

/// Writes a size as configuration does, in the largest unit that keeps it whole.
pub fn format_size(bytes: u64) -> String {
    SIZE_UNITS
        .iter()
        .find(|(_, size)| bytes != 0 && bytes.is_multiple_of(*size))
        .map_or_else(
            || format!("{bytes}B"),
            |(unit, size)| format!("{}{unit}", bytes / size),
        )
}

const DAY_MILLIS: u64 = 86_400_000;
// Largest first, so formatting picks the largest unit that divides a value.
const DURATION_UNITS: [(&str, u64); 5] = [
    ("d", DAY_MILLIS),
    ("h", 3_600_000),
    ("m", 60_000),
    ("s", 1_000),
    ("ms", 1),
];
const SIZE_UNITS: [(&str, u64); 7] = [
    ("GiB", 1 << 30),
    ("GB", 1_000_000_000),
    ("MiB", 1 << 20),
    ("MB", 1_000_000),
    ("KiB", 1 << 10),
    ("KB", 1_000),
    ("B", 1),
];

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Span(Duration);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct Bytes(u64);

impl Display for Span {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&format_duration(self.0))
    }
}

impl sealed::Count for Span {
    fn one_less(self) -> Option<Self> {
        self.0.checked_sub(Duration::from_millis(1)).map(Self)
    }

    fn one_more(self) -> Option<Self> {
        self.0.checked_add(Duration::from_millis(1)).map(Self)
    }
}

impl Display for Bytes {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(&format_size(self.0))
    }
}

impl sealed::Count for Bytes {
    fn one_less(self) -> Option<Self> {
        self.0.checked_sub(1).map(Self)
    }

    fn one_more(self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}

fn parse(text: &str, units: &[(&str, u64)]) -> Option<u64> {
    let (number, unit) = text.split_at(text.find(|c: char| !c.is_ascii_digit())?);
    let (_, size) = units.iter().find(|(name, _)| *name == unit)?;
    number.parse::<u64>().ok()?.checked_mul(*size)
}

/// Writes a duration as configuration does, in the largest unit that keeps it whole; one day is `24h`.
pub fn format_duration(duration: Duration) -> String {
    let millis = duration.as_millis();
    if millis == 0 {
        return "0s".to_owned();
    }
    DURATION_UNITS
        .iter()
        .map(|(unit, size)| (unit, u128::from(*size)))
        // A single day reads as `24h`.
        .find(|(unit, size)| millis.is_multiple_of(*size) && (**unit != "d" || millis > *size))
        .map_or_else(
            || format!("{millis}ms"),
            |(unit, size)| format!("{}{unit}", millis / size),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_reads_each_unit_and_formats_it_back() {
        for (text, millis) in [
            ("500ms", Some(500)),
            ("30s", Some(30_000)),
            ("15m", Some(900_000)),
            ("24h", Some(DAY_MILLIS)),
            ("90d", Some(90 * DAY_MILLIS)),
            ("0s", Some(0)),
            ("30", None),
            ("s", None),
            ("1.5s", None),
            ("-1s", None),
            ("1 s", None),
            ("1w", None),
            ("18446744073709551615d", None),
        ] {
            assert_eq!(parse(text, &DURATION_UNITS), millis, "{text}");
            if let Some(millis) = millis {
                assert_eq!(format_duration(Duration::from_millis(millis)), text);
            }
        }
    }

    #[test]
    fn parse_reads_each_size_unit_and_formats_it_back() {
        for (text, bytes) in [
            ("0B", Some(0)),
            ("999B", Some(999)),
            ("5KB", Some(5_000)),
            ("5KiB", Some(5 << 10)),
            ("100MB", Some(100_000_000)),
            ("8MiB", Some(8 << 20)),
            ("2GB", Some(2_000_000_000)),
            ("2GiB", Some(2 << 30)),
            ("8", None),
            ("8mib", None),
            ("18446744073709551615GiB", None),
        ] {
            assert_eq!(parse(text, &SIZE_UNITS), bytes, "{text}");
            if let Some(bytes) = bytes {
                assert_eq!(format_size(bytes), text);
            }
        }
    }
}
