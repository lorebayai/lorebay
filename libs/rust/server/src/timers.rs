use std::time::Duration;

use lorebay_config::SectionsError;
use serde::{Deserialize, Deserializer, de::Error};
use typed_builder::TypedBuilder;

/// Core timers accept whole seconds, minutes, hours or days, from 1 second to 3650 days.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Timers {
    /// Claim renewal interval.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(1800))]
    pub claim_lease: Duration,
    /// Delay before a task becomes quiet.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(14400))]
    pub quiet: Duration,
    /// Early quiet interval.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(1800))]
    pub quiet_early: Duration,
    /// Request reminder interval.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(14400))]
    pub request_reminder: Duration,
    /// Delay before a task lapses.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(86400))]
    pub lapse: Duration,
    /// Digest interval.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(86400))]
    pub digest: Duration,
    /// Unused sign-in lifetime.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(3888000))]
    pub sign_in_unused: Duration,
    /// Disconnected sign-in lifetime.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(7776000))]
    pub sign_in_disconnect: Duration,
    /// Unused OAuth client lifetime.
    #[serde(deserialize_with = "duration")]
    #[builder(default = Duration::from_secs(604800))]
    pub oauth_client_unused: Duration,
}

impl Default for Timers {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Timers {
    pub(crate) fn validate(&self) -> Result<(), SectionsError> {
        for (name, value) in [
            ("claim_lease", self.claim_lease),
            ("quiet", self.quiet),
            ("quiet_early", self.quiet_early),
            ("request_reminder", self.request_reminder),
            ("lapse", self.lapse),
            ("digest", self.digest),
            ("sign_in_unused", self.sign_in_unused),
            ("sign_in_disconnect", self.sign_in_disconnect),
            ("oauth_client_unused", self.oauth_client_unused),
        ] {
            if !(Duration::from_secs(1)..=Duration::from_secs(MAX_SECONDS)).contains(&value) {
                return Err(SectionsError::Invalid {
                    key: format!("timers.{name}"),
                    reason: "must be between 1 second and 3650 days".into(),
                });
            }
        }
        Ok(())
    }
}

const MAX_SECONDS: u64 = 315_360_000;

fn duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let value = String::deserialize(deserializer)?;
    let parsed = value
        .get(..value.len().saturating_sub(1))
        .filter(|number| !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit()))
        .and_then(|number| number.parse::<u64>().ok());
    let unit = match value.as_bytes().last() {
        Some(b's') => 1,
        Some(b'm') => 60,
        Some(b'h') => 3600,
        Some(b'd') => 86400,
        _ => 0,
    };
    parsed
        .and_then(|number| number.checked_mul(unit))
        .filter(|seconds| (1..=MAX_SECONDS).contains(seconds))
        .map(Duration::from_secs)
        .ok_or_else(|| D::Error::custom("expected a whole duration from 1s to 3650d"))
}
