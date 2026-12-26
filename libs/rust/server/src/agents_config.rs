use std::ops::RangeInclusive;

use lorebay_config::Group;
use serde::Deserialize;
use typed_builder::TypedBuilder;

const DEFAULT_FEED_CARDS: usize = 25;
const DEFAULT_FEED_CHANGES: usize = 5;
const DEFAULT_FEED_TEXT: usize = 200;

const FEED_CARDS_RANGE: RangeInclusive<usize> = 1..=100;
const FEED_CHANGES_RANGE: RangeInclusive<usize> = 1..=50;
const FEED_TEXT_RANGE: RangeInclusive<usize> = 50..=2_000;

/// The server config's `agents` section, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AgentsConfig {
    pub advanced: AdvancedAgentsConfig,
}

/// The `agents.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AdvancedAgentsConfig {
    pub feed: FeedToolConfig,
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

impl AgentsConfig {
    /// Checks `agents.advanced.feed` through `group`, returning the checked limits.
    pub(crate) fn check(&self, group: &mut Group<'_>) -> FeedToolLimits {
        let mut advanced = group.group("advanced");
        let mut feed = advanced.group("feed");
        FeedToolLimits {
            cards: check_range(
                self.advanced.feed.cards,
                DEFAULT_FEED_CARDS,
                FEED_CARDS_RANGE,
                "cards",
                &mut feed,
            ),
            changes: check_range(
                self.advanced.feed.changes,
                DEFAULT_FEED_CHANGES,
                FEED_CHANGES_RANGE,
                "changes",
                &mut feed,
            ),
            text: check_range(
                self.advanced.feed.text,
                DEFAULT_FEED_TEXT,
                FEED_TEXT_RANGE,
                "text",
                &mut feed,
            ),
        }
    }
}

fn check_range(
    value: Option<usize>,
    default: usize,
    range: RangeInclusive<usize>,
    key: &str,
    group: &mut Group<'_>,
) -> usize {
    let value = value.unwrap_or(default);
    if !range.contains(&value) {
        group.refuse(
            key,
            format!("a whole number from {} to {}", range.start(), range.end()),
        );
    }
    value
}
