use std::collections::BTreeMap;
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group};
use lorebay_types::Secret;
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use crate::DEFAULT_DIGEST_TIMER;

/// The default digest hour in the reader's time zone.
pub const DEFAULT_DIGEST_HOUR: u8 = 8;

/// The server config's `notifications` section.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(setter(into)))]
pub struct Config {
    /// Unsubscribe signing keys by key ID, each base64url of at least 32 bytes. New links use the highest ID.
    #[builder(default = BTreeMap::new())]
    pub unsubscribe_keys: BTreeMap<u8, Secret<String>>,
}

/// The configured digest timer interval shared through startup parts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DigestTimer(pub Duration);

impl DigestTimer {
    /// Checks `timers.digest`, `1s` to `3650d`, through the `timers` group and builds the timer.
    pub fn check(written: Option<&DurationText>, group: &mut Group<'_>) -> Self {
        Self(
            group
                .duration("digest", written, DEFAULT_DIGEST_TIMER, TIMER_RANGE)
                .value,
        )
    }
}

impl Default for DigestTimer {
    fn default() -> Self {
        Self(DEFAULT_DIGEST_TIMER)
    }
}

const TIMER_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(3650 * 86_400);
