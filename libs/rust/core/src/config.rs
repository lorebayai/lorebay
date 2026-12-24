use std::num::{NonZeroU32, NonZeroUsize};
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Group, parse_whole_duration};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use typed_builder::TypedBuilder;

/// The server config's `core` section.
#[derive(Clone, Debug, Deserialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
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
    /// How long a started file upload and its address last: whole seconds, `1s` to `24h`.
    #[builder(default = DEFAULT_UPLOAD_STORE_LIFETIME)]
    #[serde(deserialize_with = "whole_duration")]
    pub upload_store_lifetime: Duration,
}

impl Config {
    /// Checks core settings through `group`, reporting any out-of-range value.
    pub fn check(&self, group: &mut Group<'_>) {
        let every = self.agent_activity_saved_every;
        if every.subsec_nanos() != 0 || !AGENT_ACTIVITY_SAVED_EVERY_RANGE.contains(&every) {
            group.refuse(
                "agent_activity_saved_every",
                "a whole duration from 1s to 1h",
            );
        }
        let lifetime = self.upload_store_lifetime;
        if lifetime.subsec_nanos() != 0 || !UPLOAD_STORE_LIFETIME_RANGE.contains(&lifetime) {
            group.refuse("upload_store_lifetime", "a whole duration from 1s to 24h");
        }
        group.count(
            "exports_at_once",
            Some(self.exports_at_once.get()),
            DEFAULT_EXPORTS_AT_ONCE.get(),
            1..=EXPORTS_AT_ONCE_MAX,
        );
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
// A multipart write must finish before the one-day lifecycle and local orphan cleanup.
const UPLOAD_STORE_LIFETIME_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=DEFAULT_UPLOAD_STORE_LIFETIME;
const DEFAULT_UPLOAD_STORE_LIFETIME: Duration = Duration::from_secs(24 * 3600);

fn whole_duration<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Duration, D::Error> {
    let value = String::deserialize(deserializer)?;
    parse_whole_duration(&value).ok_or_else(|| D::Error::custom("expected a whole duration"))
}
