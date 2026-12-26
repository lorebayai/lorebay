use chrono::{DateTime, Datelike, SecondsFormat, Timelike, Utc};
use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use utoipa::ToSchema;

/// An RFC 3339 time in UTC with `Z` and milliseconds, such as `2026-11-26T02:42:13.123Z`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, ToSchema)]
#[schema(value_type = String, format = DateTime)]
pub struct ApiTime(pub DateTime<Utc>);

impl ApiTime {
    pub fn from_millis(millis: i64) -> Option<Self> {
        let time = Self(DateTime::from_timestamp_millis(millis)?);
        time.validate().ok().map(|()| time)
    }

    /// Parses an RFC 3339 time in UTC (`Z` or `+00:00`), with or without a fraction.
    pub fn parse_utc(value: &str) -> Option<Self> {
        let time = DateTime::parse_from_rfc3339(value).ok()?;
        if time.offset().local_minus_utc() != 0 {
            return None;
        }
        let time = Self(time.to_utc());
        time.validate().ok().map(|()| time)
    }

    fn validate(self) -> Result<(), &'static str> {
        let time = self.0;
        if !(0..=9999).contains(&time.year()) {
            return Err("RFC 3339 requires a four-digit year");
        }
        // Chrono represents a leap second as an extended fraction of a second.
        if time.nanosecond() >= NANOS_PER_SECOND
            && ((time.hour(), time.minute(), time.second()) != (23, 59, 59)
                || time.day() != u32::from(time.num_days_in_month()))
        {
            return Err("A UTC leap second must end the last day of a month");
        }
        Ok(())
    }

    /// Formats the timestamp as RFC 3339 in UTC with `Z` and milliseconds.
    pub fn wire_value(self) -> String {
        self.0.to_rfc3339_opts(SecondsFormat::Millis, true)
    }
}

impl Serialize for ApiTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.validate().map_err(S::Error::custom)?;
        serializer.serialize_str(&self.wire_value())
    }
}

impl<'de> Deserialize<'de> for ApiTime {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        let time = DateTime::parse_from_rfc3339(&value).map_err(D::Error::custom)?;
        let time = Self(time.to_utc());
        time.validate().map_err(D::Error::custom)?;
        if value != time.wire_value() {
            return Err(D::Error::custom(
                "Send an RFC 3339 time in UTC with Z and milliseconds.",
            ));
        }
        Ok(time)
    }
}

const NANOS_PER_SECOND: u32 = 1_000_000_000;
