use std::time::Duration;

use lorebay_config::{ConfigDiagnostic, DiagnosticLevel, FieldPresence, SectionsError};
use serde::{Deserialize, Deserializer, de::Error};
use serde_json::Value;
use typed_builder::TypedBuilder;

/// Core timers accept whole seconds, minutes, hours or days, from 1 second to 3650 days.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[serde(from = "RawTimers")]
#[builder(field_defaults(setter(into)))]
pub struct Timers {
    /// Claim renewal interval.
    #[builder(default = Duration::from_secs(1800))]
    pub claim_lease: Duration,
    /// Delay before a task becomes quiet.
    #[builder(default = Duration::from_secs(14400))]
    pub quiet: Duration,
    /// Early quiet interval.
    #[builder(default = Duration::from_secs(1800))]
    pub quiet_early: Duration,
    /// Request reminder interval.
    #[builder(default = Duration::from_secs(14400))]
    pub request_reminder: Duration,
    /// Delay before a task lapses.
    #[builder(default = Duration::from_secs(86400))]
    pub lapse: Duration,
    /// Digest interval.
    #[builder(default = Duration::from_secs(86400))]
    pub digest: Duration,
    /// Unused sign-in lifetime.
    #[builder(default = Duration::from_secs(3888000))]
    pub sign_in_unused: Duration,
    /// Disconnected sign-in lifetime.
    #[builder(default = Duration::from_secs(7776000))]
    pub sign_in_disconnect: Duration,
    /// Ended agent sign-in retention window.
    #[builder(default = DEFAULT_SIGN_IN_RETENTION)]
    pub sign_in_retention: Duration,
    /// Unused OAuth client lifetime.
    #[builder(default = Duration::from_secs(604800))]
    pub oauth_client_unused: Duration,
    #[builder(default = Vec::new(), setter(skip))]
    diagnostics: Vec<ConfigDiagnostic>,
    #[builder(default = false, setter(skip))]
    loaded_from_serde: bool,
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
            ("sign_in_retention", self.sign_in_retention),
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

    pub(crate) fn diagnostics(&self) -> &[ConfigDiagnostic] {
        &self.diagnostics
    }

    pub(crate) fn record_omitted_defaults(&mut self) {
        if !self.loaded_from_serde {
            self.loaded_from_serde = true;
            self.diagnostics.push(omitted_retention_diagnostic());
        }
    }
}

const DEFAULT_SIGN_IN_RETENTION: Duration = Duration::from_secs(30 * 86_400);
const MAX_SECONDS: u64 = 315_360_000;

#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
struct RawTimers {
    #[serde(deserialize_with = "duration")]
    claim_lease: Duration,
    #[serde(deserialize_with = "duration")]
    quiet: Duration,
    #[serde(deserialize_with = "duration")]
    quiet_early: Duration,
    #[serde(deserialize_with = "duration")]
    request_reminder: Duration,
    #[serde(deserialize_with = "duration")]
    lapse: Duration,
    #[serde(deserialize_with = "duration")]
    digest: Duration,
    #[serde(deserialize_with = "duration")]
    sign_in_unused: Duration,
    #[serde(deserialize_with = "duration")]
    sign_in_disconnect: Duration,
    sign_in_retention: FieldPresence,
    #[serde(deserialize_with = "duration")]
    oauth_client_unused: Duration,
}

impl Default for RawTimers {
    fn default() -> Self {
        let base = Timers::default();
        Self {
            claim_lease: base.claim_lease,
            quiet: base.quiet,
            quiet_early: base.quiet_early,
            request_reminder: base.request_reminder,
            lapse: base.lapse,
            digest: base.digest,
            sign_in_unused: base.sign_in_unused,
            sign_in_disconnect: base.sign_in_disconnect,
            sign_in_retention: FieldPresence::Absent,
            oauth_client_unused: base.oauth_client_unused,
        }
    }
}

impl From<RawTimers> for Timers {
    fn from(raw: RawTimers) -> Self {
        let mut diagnostics = Vec::new();
        let sign_in_retention = match raw.sign_in_retention {
            FieldPresence::Absent => {
                diagnostics.push(omitted_retention_diagnostic());
                DEFAULT_SIGN_IN_RETENTION
            }
            FieldPresence::Present(Value::String(text)) => match parse_duration(&text) {
                Ok(parsed) => parsed,
                Err(reason) => {
                    diagnostics.push(invalid_retention_diagnostic(reason));
                    DEFAULT_SIGN_IN_RETENTION
                }
            },
            FieldPresence::Present(_) => {
                diagnostics.push(invalid_retention_diagnostic(
                    "expected a whole duration from 1s to 3650d",
                ));
                DEFAULT_SIGN_IN_RETENTION
            }
        };
        Self {
            claim_lease: raw.claim_lease,
            quiet: raw.quiet,
            quiet_early: raw.quiet_early,
            request_reminder: raw.request_reminder,
            lapse: raw.lapse,
            digest: raw.digest,
            sign_in_unused: raw.sign_in_unused,
            sign_in_disconnect: raw.sign_in_disconnect,
            sign_in_retention,
            oauth_client_unused: raw.oauth_client_unused,
            diagnostics,
            loaded_from_serde: true,
        }
    }
}

fn omitted_retention_diagnostic() -> ConfigDiagnostic {
    ConfigDiagnostic {
        level: DiagnosticLevel::Info,
        key: "timers.sign_in_retention",
        message: "timers.sign_in_retention is not set; using the default 30d".into(),
    }
}

fn invalid_retention_diagnostic(reason: &str) -> ConfigDiagnostic {
    ConfigDiagnostic {
        level: DiagnosticLevel::Warn,
        key: "timers.sign_in_retention",
        message: format!("timers.sign_in_retention is invalid ({reason}); using the default 30d"),
    }
}

fn parse_duration(value: &str) -> Result<Duration, &'static str> {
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
        .ok_or("expected a whole duration from 1s to 3650d")
}

fn duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let value = String::deserialize(deserializer)?;
    parse_duration(&value).map_err(D::Error::custom)
}
