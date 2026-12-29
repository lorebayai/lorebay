use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{Checked, CountText, DurationText, Group, format_duration};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

/// The live bus shared by this process's consumers and streams.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveBusBackend {
    #[default]
    InProcess,
    Postgres,
}

/// The server config's `live` section.
#[derive(Clone, Debug, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
#[serde(default)]
pub struct Config {
    #[builder(default = LiveBusBackend::InProcess)]
    pub bus: LiveBusBackend,
    /// Added to a page's read age to cover the trip of its stream request; below `replay_seconds`, 2000 by default.
    #[builder(default = None)]
    pub replay_margin_ms: Option<u64>,
    /// How long a process remembers what it heard, for a stream that opens late; positive, 30 by default.
    #[builder(default = None)]
    pub replay_seconds: Option<u64>,
    #[builder(default = AdvancedConfig::default())]
    pub advanced: AdvancedConfig,
}

/// The `live.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct AdvancedConfig {
    /// How long a viewer is shown after the last word of them, `10s` to `5m`; `30s` by default.
    pub viewer_shown_for: Option<DurationText>,
    pub reload: ReloadConfig,
    /// How often a stream checks again that its person may read it, `100ms` to `3s`; `1s` by default.
    pub recheck_access: Option<DurationText>,
    /// How long an idle stream waits to send a keep-alive, `5s` to `60s`; `15s` by default.
    /// Keep it under the proxy's idle limit.
    pub keep_alive: Option<DurationText>,
    /// The spaces one page follows, 1 to 500; 100 by default.
    pub spaces_followed: Option<i64>,
    /// The changes a page queues before it reloads, 10 to 10,000; 100 by default. The live bus holds ten times this.
    pub queued_changes: Option<i64>,
    /// The people one question about viewers names, 1 to 100; 20 by default.
    pub viewers_asked: Option<i64>,
}

/// The `live.advanced.reload` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
#[serde(default)]
pub struct ReloadConfig {
    /// How late hints may run before every open page reloads, `5s` to `5m` and more than a write and
    /// a poll together; `10s` or twice that sum, whichever is larger, by default.
    pub after: Option<DurationText>,
    /// The least time between two reloads of a page, and the time pages spread one over, `1s` to `60s`; `5s` by default.
    pub at_most_every: Option<DurationText>,
}

/// The pace and batch keys in the server capacity tables.
#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CapacityConfig {
    pub outbox_check: Option<DurationText>,
    pub outbox_age: Option<DurationText>,
    pub outbox_drain: Option<DurationText>,
    pub bus_reconnect: Option<DurationText>,
    pub local_drain: Option<DurationText>,
    pub outbox_batch: Option<CountText>,
}

/// The `live` section's checked numbers.
#[derive(Clone, Copy, Debug, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct Settings {
    #[builder(default = Duration::from_secs(1))]
    pub outbox_check: Duration,
    #[builder(default = crate::OUTBOX_AGE)]
    pub outbox_age: Duration,
    #[builder(default = Duration::from_millis(100))]
    pub outbox_drain: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub bus_reconnect: Duration,
    #[builder(default = Duration::from_millis(20))]
    pub local_drain: Duration,
    #[builder(default = 500)]
    pub outbox_batch: u64,
    #[builder(default = Replay::default())]
    pub replay: Replay,
    #[builder(default = Duration::from_secs(30))]
    pub viewer_shown_for: Duration,
    #[builder(default = DEFAULT_RELOAD_AFTER)]
    pub reload_after: Duration,
    #[builder(default = Duration::from_secs(5))]
    pub reload_at_most_every: Duration,
    #[builder(default = Duration::from_secs(1))]
    pub recheck_access: Duration,
    #[builder(default = Duration::from_secs(15))]
    pub keep_alive: Duration,
    #[builder(default = 100_usize)]
    pub spaces_followed: usize,
    #[builder(default = 100_usize)]
    pub queued_changes: usize,
    /// Core answers the question about viewers; the server hands it this number.
    #[builder(default = 20_usize)]
    pub viewers_asked: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Self::builder().build()
    }
}

/// Built replay window and margin for `Hub`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Replay {
    pub(crate) margin: Duration,
    pub(crate) window: Duration,
}

impl Default for Config {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl Default for Replay {
    fn default() -> Self {
        Self {
            margin: Duration::from_millis(DEFAULT_REPLAY_MARGIN_MS),
            window: Duration::from_secs(DEFAULT_REPLAY_SECONDS),
        }
    }
}

impl Config {
    /// Checks the `live` section through `group` and builds the numbers. `write_time` and
    /// `event_poll` are the checked times that `advanced.reload.after` must exceed.
    pub fn check(
        &self,
        group: &mut Group<'_>,
        write_time: &Checked<Duration>,
        event_poll: &Checked<Duration>,
    ) -> Settings {
        let mut settings = Settings {
            replay: self.check_replay(group),
            ..Settings::default()
        };
        let mut advanced = group.group("advanced");
        self.advanced
            .check_times(&mut advanced, write_time, event_poll, &mut settings);
        self.advanced.check_counts(&mut advanced, &mut settings);
        settings
    }

    fn check_replay(&self, group: &mut Group<'_>) -> Replay {
        let margin = group.count(
            "replay_margin_ms",
            self.replay_margin_ms,
            DEFAULT_REPLAY_MARGIN_MS,
            0..,
        );
        let window = group.count(
            "replay_seconds",
            self.replay_seconds,
            DEFAULT_REPLAY_SECONDS,
            1..,
        );
        let margin_duration = Duration::from_millis(margin.value);
        let window_duration = Duration::from_secs(window.value);
        if margin_duration >= window_duration {
            let allowed = match window
                .value
                .checked_mul(1000)
                .and_then(|ms| ms.checked_sub(1))
            {
                Some(max) => format!("0 to {max}"),
                None => "less than replay_seconds".to_owned(),
            };
            group.refuse_number(&margin, allowed, &[&window]);
        }
        Replay {
            margin: margin_duration,
            window: window_duration,
        }
    }
}

impl AdvancedConfig {
    fn check_times(
        &self,
        group: &mut Group<'_>,
        write_time: &Checked<Duration>,
        event_poll: &Checked<Duration>,
        settings: &mut Settings,
    ) {
        settings.viewer_shown_for = group
            .duration(
                "viewer_shown_for",
                self.viewer_shown_for.as_ref(),
                settings.viewer_shown_for,
                VIEWER_SHOWN_FOR_RANGE,
            )
            .value;
        settings.recheck_access = group
            .duration(
                "recheck_access",
                self.recheck_access.as_ref(),
                settings.recheck_access,
                RECHECK_ACCESS_RANGE,
            )
            .value;
        settings.keep_alive = group
            .duration(
                "keep_alive",
                self.keep_alive.as_ref(),
                settings.keep_alive,
                KEEP_ALIVE_RANGE,
            )
            .value;
        let mut reload = group.group("reload");
        // A hint waits for its write to commit and then for the next poll.
        let late = write_time.value + event_poll.value;
        let after = reload.duration(
            "after",
            self.reload.after.as_ref(),
            DEFAULT_RELOAD_AFTER.max(2 * late),
            RELOAD_AFTER_RANGE,
        );
        if after.value <= late {
            let allowed = format!("more than {}", format_duration(late));
            reload.refuse_number(&after, allowed, &[write_time, event_poll]);
        }
        settings.reload_after = after.value;
        settings.reload_at_most_every = reload
            .duration(
                "at_most_every",
                self.reload.at_most_every.as_ref(),
                settings.reload_at_most_every,
                RELOAD_AT_MOST_EVERY_RANGE,
            )
            .value;
    }

    fn check_counts(&self, group: &mut Group<'_>, settings: &mut Settings) {
        group.counts([
            (
                "spaces_followed",
                self.spaces_followed,
                &mut settings.spaces_followed,
                SPACES_FOLLOWED_RANGE,
            ),
            (
                "queued_changes",
                self.queued_changes,
                &mut settings.queued_changes,
                QUEUED_CHANGES_RANGE,
            ),
            (
                "viewers_asked",
                self.viewers_asked,
                &mut settings.viewers_asked,
                VIEWERS_ASKED_RANGE,
            ),
        ]);
    }
}

impl CapacityConfig {
    /// Checks the pace and batch keys in the server capacity tables.
    pub fn check_paces(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let mut advanced = group.group("advanced");
        let mut paces = advanced.group("paces");
        let check = paces.duration(
            "outbox_check",
            self.outbox_check.as_ref(),
            settings.outbox_check,
            OUTBOX_CHECK_RANGE,
        );
        // Leave 500 ms inside the 3 s live recovery guarantee for draining and delivery.
        let default_age = crate::OUTBOX_AGE.min(MAX_OUTBOX_WAIT.saturating_sub(check.value));
        let age = paces.duration(
            "outbox_age",
            self.outbox_age.as_ref(),
            default_age,
            OUTBOX_AGE_RANGE,
        );
        if age.value.saturating_add(check.value) > MAX_OUTBOX_WAIT {
            let max_age = MAX_OUTBOX_WAIT.saturating_sub(check.value);
            let allowed = format!("{} or less", format_duration(max_age));
            paces.refuse_number(&age, allowed, &[&check]);
        }
        settings.outbox_check = check.value;
        settings.outbox_age = age.value;
        paces.durations([
            (
                "outbox_drain",
                self.outbox_drain.as_ref(),
                &mut settings.outbox_drain,
                Duration::from_millis(10)..=Duration::from_secs(1),
            ),
            (
                "bus_reconnect",
                self.bus_reconnect.as_ref(),
                &mut settings.bus_reconnect,
                Duration::from_millis(100)..=Duration::from_secs(30),
            ),
            (
                "local_drain",
                self.local_drain.as_ref(),
                &mut settings.local_drain,
                Duration::from_millis(1)..=Duration::from_secs(1),
            ),
        ]);
        settings.outbox_batch = advanced
            .group("batches")
            .count_text(
                "live_outbox",
                self.outbox_batch.as_ref(),
                settings.outbox_batch,
                10..=1000,
            )
            .value;
    }
}

const DEFAULT_RELOAD_AFTER: Duration = Duration::from_secs(10);
const MAX_OUTBOX_WAIT: Duration = Duration::from_millis(2_500);
const OUTBOX_AGE_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(2);
const OUTBOX_CHECK_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(2);
const KEEP_ALIVE_RANGE: RangeInclusive<Duration> = Duration::from_secs(5)..=Duration::from_secs(60);
const QUEUED_CHANGES_RANGE: RangeInclusive<usize> = 10..=10_000;
const RECHECK_ACCESS_RANGE: RangeInclusive<Duration> =
    Duration::from_millis(100)..=Duration::from_secs(3);
const RELOAD_AFTER_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(5)..=Duration::from_secs(300);
const RELOAD_AT_MOST_EVERY_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(1)..=Duration::from_secs(60);
const SPACES_FOLLOWED_RANGE: RangeInclusive<usize> = 1..=500;
const VIEWERS_ASKED_RANGE: RangeInclusive<usize> = 1..=100;
const VIEWER_SHOWN_FOR_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(10)..=Duration::from_secs(300);
const DEFAULT_REPLAY_MARGIN_MS: u64 = 2_000;
const DEFAULT_REPLAY_SECONDS: u64 = 30;
