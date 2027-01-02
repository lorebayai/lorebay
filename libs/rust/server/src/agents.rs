use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group};
use serde::Deserialize;
use typed_builder::TypedBuilder;

const DEFAULT_FEED_CARDS: usize = 25;
const DEFAULT_FEED_CHANGES: usize = 5;
const DEFAULT_FEED_TEXT: usize = 200;
const FEED_CARDS_RANGE: RangeInclusive<usize> = 1..=100;
const FEED_CHANGES_RANGE: RangeInclusive<usize> = 1..=50;
const FEED_TEXT_RANGE: RangeInclusive<usize> = 50..=2_000;

/// The server config's `agents` section, as written; the crate that reads a key checks it.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct Agents {
    /// The writes one agent makes in a minute before it must wait, 1 to 10,000; 60 by default.
    pub writes_per_minute: Option<i64>,
    /// Live agent sign-ins per account per tenant, 1 to 1,000; 25 by default.
    pub sign_ins_per_person: Option<i64>,
    /// How long an unused agent sign-in lasts, `2s` to `3650d`; `90d` by default.
    pub disconnect_unused_after: Option<DurationText>,
    pub advanced: AgentsAdvanced,
}

/// The `agents.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AgentsAdvanced {
    /// When an unused sign-in is flagged, below `disconnect_unused_after`; half of it by default.
    pub flag_unused_after: Option<DurationText>,
    /// New agent sign-in starts per account per fixed hour, 1 to 1,000; 20 by default.
    pub sign_in_starts_per_hour: Option<i64>,
    /// Chats one sign-in keeps an agent for, 8 to 10,000; 128 by default.
    pub chats_per_sign_in: Option<i64>,
    /// How long an ended sign-in is listed, at most `history.advanced.ended_sign_ins`; the same by default.
    pub ended_shown_for: Option<DurationText>,
    /// How long an app that never had a sign-in stays registered, `1s` to `3650d`; `7d` by default.
    pub unused_app_after: Option<DurationText>,
    /// Least time between saves of a sign-in's last use, `1s` to `3650d`; `1m` by default.
    pub use_saved_every: Option<DurationText>,
    /// The tasks a session start picks its list from, 10 to 1,000; 200 by default.
    pub start_tasks_considered: Option<i64>,
    /// The waiting requests an agent's list picks from, 10 to 1,000; 100 by default.
    pub waiting_considered: Option<i64>,
    /// The characters of checkpoints a task read with its outline gives an agent, 2,000 to 100,000; 20,000 by default.
    pub checkpoint_preview: Option<i64>,
    /// Recent finished tasks returned per agent row, 1 to 100; 3 by default.
    pub finished_tasks_shown: Option<i64>,
    pub feed: FeedToolConfig,
    pub hook: HookConfig,
}

/// Plugin timing under `agents.advanced.hook`, given through discovery.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct HookConfig {
    /// Time between reminders, `1m` to `24h`; `30m` by default.
    pub reminder_every: Option<DurationText>,
    /// Pause after a failed call, `1s` to `1h`; `60s` by default.
    pub pause_after_failure: Option<DurationText>,
    /// Time between discovery refreshes, `1m` to `24h`; `1h` by default.
    pub refresh_every: Option<DurationText>,
}

/// Checked timing given to plugins through discovery.
#[derive(Clone, Copy, Debug)]
pub(crate) struct HookLimits {
    pub reminder_every: Duration,
    pub pause_after_failure: Duration,
    pub refresh_every: Duration,
}

/// Limits for the `list_feed` MCP tool under `agents.advanced.feed`.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct FeedToolConfig {
    /// Cards returned per `list_feed` part, 1 to 100; 25 by default.
    pub cards: Option<usize>,
    /// Newest changes kept per card before merging, 1 to 50; 5 by default.
    pub changes: Option<usize>,
    /// Characters kept per change text before truncation with an ellipsis, 50 to 2,000; 200 by default.
    pub text: Option<usize>,
}

/// Checked `agents.advanced.feed` limits passed to the `list_feed` MCP tool.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FeedToolLimits {
    pub cards: usize,
    pub changes: usize,
    pub text: usize,
}

impl Default for FeedToolLimits {
    fn default() -> Self {
        Self {
            cards: DEFAULT_FEED_CARDS,
            changes: DEFAULT_FEED_CHANGES,
            text: DEFAULT_FEED_TEXT,
        }
    }
}

impl Agents {
    pub(crate) fn check_hook(&self, group: &mut Group<'_>) -> HookLimits {
        let mut advanced = group.group("advanced");
        let mut hook = advanced.group("hook");
        HookLimits {
            reminder_every: hook
                .duration(
                    "reminder_every",
                    self.advanced.hook.reminder_every.as_ref(),
                    Duration::from_secs(1_800),
                    Duration::from_secs(60)..=Duration::from_secs(86_400),
                )
                .value,
            pause_after_failure: hook
                .duration(
                    "pause_after_failure",
                    self.advanced.hook.pause_after_failure.as_ref(),
                    Duration::from_secs(60),
                    Duration::from_secs(1)..=Duration::from_secs(3_600),
                )
                .value,
            refresh_every: hook
                .duration(
                    "refresh_every",
                    self.advanced.hook.refresh_every.as_ref(),
                    Duration::from_secs(3_600),
                    Duration::from_secs(60)..=Duration::from_secs(86_400),
                )
                .value,
        }
    }

    /// The keys auth reads.
    pub(crate) fn auth(&self) -> lorebay_auth::AgentsConfig {
        let advanced = &self.advanced;
        lorebay_auth::AgentsConfig::builder()
            .sign_ins_per_person(self.sign_ins_per_person)
            .disconnect_unused_after(self.disconnect_unused_after.clone())
            .flag_unused_after(advanced.flag_unused_after.clone())
            .sign_in_starts_per_hour(advanced.sign_in_starts_per_hour)
            .chats_per_sign_in(advanced.chats_per_sign_in)
            .ended_shown_for(advanced.ended_shown_for.clone())
            .unused_app_after(advanced.unused_app_after.clone())
            .use_saved_every(advanced.use_saved_every.clone())
            .build()
    }

    /// The keys Core reads.
    pub(crate) fn core(&self) -> lorebay_core::AgentsConfig {
        let advanced = &self.advanced;
        lorebay_core::AgentsConfig::builder()
            .writes_per_minute(self.writes_per_minute)
            .start_tasks_considered(advanced.start_tasks_considered)
            .waiting_considered(advanced.waiting_considered)
            .checkpoint_preview(advanced.checkpoint_preview)
            .finished_tasks_shown(advanced.finished_tasks_shown)
            .build()
    }

    /// Checks `agents.advanced.feed` through the `agents` group.
    pub(crate) fn check_feed(&self, group: &mut Group<'_>) -> FeedToolLimits {
        let mut advanced = group.group("advanced");
        let mut feed = advanced.group("feed");
        FeedToolLimits {
            cards: feed
                .count(
                    "cards",
                    self.advanced.feed.cards,
                    DEFAULT_FEED_CARDS,
                    FEED_CARDS_RANGE,
                )
                .value,
            changes: feed
                .count(
                    "changes",
                    self.advanced.feed.changes,
                    DEFAULT_FEED_CHANGES,
                    FEED_CHANGES_RANGE,
                )
                .value,
            text: feed
                .count(
                    "text",
                    self.advanced.feed.text,
                    DEFAULT_FEED_TEXT,
                    FEED_TEXT_RANGE,
                )
                .value,
        }
    }
}
