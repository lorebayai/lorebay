use std::num::{NonZeroU32, NonZeroUsize};
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{SectionsError, parse_whole_duration};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use typed_builder::TypedBuilder;

/// The server config's `core` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Least time between saves of an agent's last call: whole seconds, `1s` to `1h`.
    #[builder(default = DEFAULT_AGENT_ACTIVITY_SAVED_EVERY)]
    #[serde(deserialize_with = "whole_duration")]
    pub agent_activity_saved_every: Duration,
    /// The finding entries a goal check shows; a run of failures counts as one.
    #[builder(default = DEFAULT_CHECK_FINDINGS_SHOWN)]
    pub check_findings_shown: NonZeroU32,
    /// Exports one process builds side by side, each of a different namespace: 1 to 16.
    #[builder(default = DEFAULT_EXPORTS_AT_ONCE)]
    pub exports_at_once: NonZeroUsize,
    /// The old slugs a namespace keeps. Lowering it frees none; a namespace at or past it adds none.
    #[builder(default = DEFAULT_KEPT_SLUGS_MAX)]
    pub kept_slugs_max: NonZeroU32,
}

impl Config {
    /// Refuses a value out of its range, naming its key.
    pub fn validate(&self) -> Result<(), SectionsError> {
        let every = self.agent_activity_saved_every;
        if every.subsec_nanos() != 0 || !AGENT_ACTIVITY_SAVED_EVERY_RANGE.contains(&every) {
            return Err(SectionsError::Invalid {
                key: "core.agent_activity_saved_every".into(),
                reason: "expected a whole duration from 1s to 1h".into(),
            });
        }
        if self.exports_at_once.get() > EXPORTS_AT_ONCE_MAX {
            return Err(SectionsError::Invalid {
                key: "core.exports_at_once".into(),
                reason: "expected a whole number from 1 to 16".into(),
            });
        }
        Ok(())
    }
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

// Readers of the saved time only ask about 24 h of silence, which an hour stays far inside.
const AGENT_ACTIVITY_SAVED_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3600);
const DEFAULT_AGENT_ACTIVITY_SAVED_EVERY: Duration = Duration::from_secs(60);
const DEFAULT_CHECK_FINDINGS_SHOWN: NonZeroU32 = NonZeroU32::MIN.saturating_add(19);
const DEFAULT_EXPORTS_AT_ONCE: NonZeroUsize = NonZeroUsize::MIN.saturating_add(1);
// A build holds about 25 MiB, so more would crowd out the rest of the server.
const EXPORTS_AT_ONCE_MAX: usize = 16;
const DEFAULT_KEPT_SLUGS_MAX: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);

fn whole_duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let value = String::deserialize(deserializer)?;
    parse_whole_duration(&value).ok_or_else(|| D::Error::custom("expected a whole duration"))
}
