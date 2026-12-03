use chrono::{DateTime, Datelike, SecondsFormat, Utc};
use serde::de::Error as _;
use serde::ser::Error as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use utoipa::ToSchema;

/// An RFC 3339 time in UTC with `Z` and milliseconds, such as `2026-11-26T02:42:13.123Z`.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, ToSchema)]
#[schema(value_type = String, format = DateTime)]
pub struct ApiTime(pub DateTime<Utc>);

impl ApiTime {
    fn wire_value(self) -> String {
        self.0.to_rfc3339_opts(SecondsFormat::Millis, true)
    }
}

impl Serialize for ApiTime {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        if !(0..=9999).contains(&self.0.year()) {
            return Err(S::Error::custom("RFC 3339 requires a four-digit year"));
        }
        serializer.serialize_str(&self.wire_value())
    }
}

impl<'de> Deserialize<'de> for ApiTime {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        let time = DateTime::parse_from_rfc3339(&value).map_err(D::Error::custom)?;
        let time = Self(time.to_utc());
        if value != time.wire_value() {
            return Err(D::Error::custom(
                "Send an RFC 3339 time in UTC with Z and milliseconds.",
            ));
        }
        Ok(time)
    }
}
