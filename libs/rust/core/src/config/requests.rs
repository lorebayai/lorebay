use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DURATION_RANGE, DurationText, Group};
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// The server config's `requests` section, as written; `check` builds the numbers.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct RequestsConfig {
    /// The soonest reminder about an open request, `1s` to `3650d`; `4h` by default.
    pub remind_after: Option<DurationText>,
    /// How long a held answer can be undone, `1s` to `60s`; `10s` by default.
    pub undo: Option<DurationText>,
    pub advanced: AdvancedRequestsConfig,
}

/// The `requests.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AdvancedRequestsConfig {
    pub typical_wait: TypicalWaitConfig,
    /// The typical waits before a request's reminder: 1 to 20, 2 by default.
    pub reminder_factor: Option<i64>,
    /// How far back resolved requests are listed, `1d` to `3650d`; `90d` by default.
    pub answered_shown_for: Option<DurationText>,
    /// The resolved requests given while nothing waits: 1 to 100, 5 by default.
    pub answered_shown: Option<i64>,
    /// Approved asks shown under each goal gate: 1 to 100, 10 by default.
    pub gate_approvals_shown: Option<i64>,
    /// The open requests past which an agent's count is given: 1 to 100, 5 by default.
    pub collapse_after: Option<i64>,
}

/// The `requests.advanced.typical_wait` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct TypicalWaitConfig {
    /// How far back a kind's typical wait is measured, `1d` to `365d`; `90d` by default.
    pub history: Option<DurationText>,
    /// A kind's typical wait while too few of its requests are resolved, `1m` to `7d`; `2h` by default.
    pub until_known: Option<DurationText>,
    /// The resolved requests a kind's typical wait needs: 1 to 1,000, 10 by default.
    pub samples: Option<i64>,
}

/// How long requests wait and how many are shown, checked.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestSettings {
    #[builder(default = Duration::from_secs(4 * 3600))]
    pub remind_after: Duration,
    #[builder(default = Duration::from_secs(10))]
    pub undo: Duration,
    #[builder(default = Duration::from_secs(90 * 86_400))]
    pub typical_wait_history: Duration,
    #[builder(default = Duration::from_secs(2 * 3600))]
    pub typical_wait_until_known: Duration,
    #[builder(default = 10_u32)]
    pub typical_wait_samples: u32,
    #[builder(default = 2_u32)]
    pub reminder_factor: u32,
    #[builder(default = Duration::from_secs(90 * 86_400))]
    pub answered_shown_for: Duration,
    #[builder(default = 5_u64)]
    pub answered_shown: u64,
    #[builder(default = 10_u64)]
    pub gate_approvals_shown: u64,
    #[builder(default = 5_u32)]
    pub collapse_after: u32,
}

impl Default for RequestSettings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl RequestsConfig {
    /// Checks the `requests` section through `group` and builds the numbers.
    pub fn check(&self, group: &mut Group<'_>) -> RequestSettings {
        let mut settings = RequestSettings::default();
        settings.remind_after = group
            .duration(
                "remind_after",
                self.remind_after.as_ref(),
                settings.remind_after,
                DURATION_RANGE,
            )
            .value;
        settings.undo = group
            .duration("undo", self.undo.as_ref(), settings.undo, UNDO_RANGE)
            .value;
        let mut advanced = group.group("advanced");
        self.advanced.check(&mut advanced, &mut settings);
        self.advanced
            .typical_wait
            .check(&mut advanced.group("typical_wait"), &mut settings);
        settings
    }
}

impl AdvancedRequestsConfig {
    fn check(&self, group: &mut Group<'_>, settings: &mut RequestSettings) {
        settings.reminder_factor = group
            .count(
                "reminder_factor",
                self.reminder_factor,
                settings.reminder_factor,
                REMINDER_FACTOR_RANGE,
            )
            .value;
        settings.answered_shown_for = group
            .duration(
                "answered_shown_for",
                self.answered_shown_for.as_ref(),
                settings.answered_shown_for,
                ANSWERED_SHOWN_FOR_RANGE,
            )
            .value;
        settings.answered_shown = group
            .count(
                "answered_shown",
                self.answered_shown,
                settings.answered_shown,
                ANSWERED_SHOWN_RANGE,
            )
            .value;
        settings.gate_approvals_shown = group
            .count(
                "gate_approvals_shown",
                self.gate_approvals_shown,
                settings.gate_approvals_shown,
                ANSWERED_SHOWN_RANGE,
            )
            .value;
        settings.collapse_after = group
            .count(
                "collapse_after",
                self.collapse_after,
                settings.collapse_after,
                COLLAPSE_AFTER_RANGE,
            )
            .value;
    }
}

impl TypicalWaitConfig {
    fn check(&self, group: &mut Group<'_>, settings: &mut RequestSettings) {
        settings.typical_wait_history = group
            .duration(
                "history",
                self.history.as_ref(),
                settings.typical_wait_history,
                HISTORY_RANGE,
            )
            .value;
        settings.typical_wait_until_known = group
            .duration(
                "until_known",
                self.until_known.as_ref(),
                settings.typical_wait_until_known,
                UNTIL_KNOWN_RANGE,
            )
            .value;
        settings.typical_wait_samples = group
            .count(
                "samples",
                self.samples,
                settings.typical_wait_samples,
                SAMPLES_RANGE,
            )
            .value;
    }
}

const UNDO_RANGE: RangeInclusive<Duration> = Duration::from_secs(1)..=Duration::from_secs(60);
const HISTORY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(86_400)..=Duration::from_secs(365 * 86_400);
const UNTIL_KNOWN_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(60)..=Duration::from_secs(7 * 86_400);
const SAMPLES_RANGE: RangeInclusive<u32> = 1..=1_000;
const REMINDER_FACTOR_RANGE: RangeInclusive<u32> = 1..=20;
const ANSWERED_SHOWN_FOR_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(86_400)..=Duration::from_secs(3650 * 86_400);
const ANSWERED_SHOWN_RANGE: RangeInclusive<u64> = 1..=100;
const COLLAPSE_AFTER_RANGE: RangeInclusive<u32> = 1..=100;
