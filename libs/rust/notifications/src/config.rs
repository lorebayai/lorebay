use std::collections::BTreeMap;
use std::time::Duration;

use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group, LONGEST_KEPT};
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

/// The `history.advanced` keys notifications reads, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct NotificationHistoryConfig {
    /// How long an email's record is kept, `30d` or more; `90d` by default.
    pub email_records: Option<DurationText>,
    /// How long a new update's short code stays held, `history.changes` or more; the larger of `180d` and that by default.
    pub short_code_rest: Option<DurationText>,
}

/// How long notifications keeps things, checked; among the parts its jobs read.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct NotificationHistory {
    /// `history.changes`: how far back the Inbox goes, and the least a code is held after its update goes.
    #[builder(default = Duration::from_secs(90 * 86_400))]
    pub changes: Duration,
    #[builder(default = DEFAULT_EMAIL_RECORDS)]
    pub email_records: Duration,
    #[builder(default = DEFAULT_SHORT_CODE_REST)]
    pub short_code_rest: Duration,
}

impl Default for NotificationHistory {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl NotificationHistoryConfig {
    /// Checks the keys through the `history` group. `changes` is Core's checked `history.changes`.
    pub fn check(&self, group: &mut Group<'_>, changes: &Checked<Duration>) -> NotificationHistory {
        let mut advanced = group.group("advanced");
        let records = advanced.duration(
            "email_records",
            self.email_records.as_ref(),
            DEFAULT_EMAIL_RECORDS,
            SHORTEST_EMAIL_RECORDS..,
        );
        let rest = advanced.duration(
            "short_code_rest",
            self.short_code_rest.as_ref(),
            DEFAULT_SHORT_CODE_REST.max(changes.value),
            *DURATION_RANGE.start()..,
        );
        advanced.at_least(&rest, changes);
        NotificationHistory {
            changes: changes.value.min(LONGEST_KEPT),
            email_records: records.value.min(LONGEST_KEPT),
            short_code_rest: rest.value.min(LONGEST_KEPT),
        }
    }
}

const DEFAULT_EMAIL_RECORDS: Duration = Duration::from_secs(90 * 86_400);
const DEFAULT_SHORT_CODE_REST: Duration = Duration::from_secs(180 * 86_400);
const SHORTEST_EMAIL_RECORDS: Duration = Duration::from_secs(30 * 86_400);

/// The configured digest timer interval shared through startup parts.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DigestTimer(pub Duration);

impl DigestTimer {
    /// Checks `timers.digest`, `1s` to `3650d`, through the `timers` group and builds the timer.
    pub fn check(written: Option<&DurationText>, group: &mut Group<'_>) -> Self {
        Self(
            group
                .duration("digest", written, DEFAULT_DIGEST_TIMER, DURATION_RANGE)
                .value,
        )
    }
}

impl Default for DigestTimer {
    fn default() -> Self {
        Self(DEFAULT_DIGEST_TIMER)
    }
}
