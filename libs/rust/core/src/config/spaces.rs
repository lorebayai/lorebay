use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::time::Duration;

use lorebay_config::{DurationText, Group};
use serde::Deserialize;
use typed_builder::TypedBuilder;

use super::Settings;

/// The server config's `spaces` section, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct SpacesConfig {
    pub advanced: SpacesAdvanced,
}

/// The `spaces.advanced` keys, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct SpacesAdvanced {
    /// The pins one person's Home holds, 1 to 500; 100 by default.
    pub home_pins: Option<i64>,
    /// The widgets of one Home or space layout, 6 to 200; 50 by default.
    pub home_widgets: Option<i64>,
    /// The values one Home filter offers, 1 to 200; 50 by default.
    pub home_filter_values: Option<i64>,
    /// The changes to one item this close share a card, `1m` to `24h`; `30m` by default.
    pub changes_grouped_within: Option<DurationText>,
    /// The lines of a space's Knowledge map, 20 to 2,000; 200 by default.
    pub knowledge_map_lines: Option<i64>,
    /// The characters in a search result snippet, 40 to 1,000; 160 by default.
    pub knowledge_snippet_characters: Option<i64>,
    /// The changed words a merge or comparison of an entry follows, 100 to 10,000; 2,000 by
    /// default. Its memory grows with their square.
    pub merge_words: Option<i64>,
    /// The old slugs a namespace keeps, 1 to 100; 10 by default. Lowering it frees none; a
    /// namespace at or past it adds none.
    pub old_names_kept: Option<i64>,
    /// The entries around a proposed one that its review shows, 10 to 500; 60 by default.
    pub neighbors_shown: Option<i64>,
    /// The bars of a space's change count when none are asked for, 1 to 8; 5 by default.
    pub change_bars: Option<i64>,
    pub diff: DiffConfig,
}

/// The `spaces.advanced.diff` keys, as written, all in words.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct DiffConfig {
    /// The unchanged words shown beside a change, 0 to 50; 4 by default.
    pub context: Option<i64>,
    /// The fewest unchanged words worth folding, 1 to 100; 8 by default.
    pub fold_from: Option<i64>,
    /// The changed words past which a comparison folds nothing, 100 to 10,000; 200 by default.
    pub whole_from: Option<i64>,
}

/// The limits of Home, Knowledge comparison and space pages, checked.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct SpaceLimits {
    pub home_pins: usize,
    pub home_widgets: usize,
    pub home_filter_values: usize,
    pub changes_grouped_within: Duration,
    pub knowledge_map_lines: usize,
    pub knowledge_snippet_characters: usize,
    pub merge_words: usize,
    pub old_names_kept: NonZeroU32,
    pub neighbors_shown: usize,
    pub change_bars: u8,
    pub diff: DiffSettings,
}

/// How a comparison of two texts folds what didn't change, in words.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct DiffSettings {
    pub context: usize,
    pub fold_from: usize,
    pub whole_from: usize,
}

impl SpacesConfig {
    /// Checks every key through the `spaces` group and sets Core's numbers.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) {
        let mut group = group.group("advanced");
        let spaces = &mut settings.spaces;
        self.advanced.check_counts(&mut group, spaces);
        spaces.changes_grouped_within = group
            .duration(
                "changes_grouped_within",
                self.advanced.changes_grouped_within.as_ref(),
                spaces.changes_grouped_within,
                CHANGES_GROUPED_WITHIN_RANGE,
            )
            .value;
        let names = group.count(
            "old_names_kept",
            self.advanced.old_names_kept,
            spaces.old_names_kept.get(),
            OLD_NAMES_KEPT_RANGE,
        );
        spaces.old_names_kept = NonZeroU32::new(names.value).unwrap_or(spaces.old_names_kept);
        spaces.change_bars = group
            .count(
                "change_bars",
                self.advanced.change_bars,
                spaces.change_bars,
                CHANGE_BARS_RANGE,
            )
            .value;
        self.advanced.diff.check(&mut group, &mut spaces.diff);
    }
}

impl SpacesAdvanced {
    fn check_counts(&self, group: &mut Group<'_>, spaces: &mut SpaceLimits) {
        for (key, written, value, allowed) in [
            (
                "home_pins",
                self.home_pins,
                &mut spaces.home_pins,
                HOME_PINS_RANGE,
            ),
            (
                "home_widgets",
                self.home_widgets,
                &mut spaces.home_widgets,
                HOME_WIDGETS_RANGE,
            ),
            (
                "home_filter_values",
                self.home_filter_values,
                &mut spaces.home_filter_values,
                HOME_LIST_RANGE,
            ),
            (
                "knowledge_map_lines",
                self.knowledge_map_lines,
                &mut spaces.knowledge_map_lines,
                KNOWLEDGE_MAP_LINES_RANGE,
            ),
            (
                "knowledge_snippet_characters",
                self.knowledge_snippet_characters,
                &mut spaces.knowledge_snippet_characters,
                40..=1_000,
            ),
            (
                "merge_words",
                self.merge_words,
                &mut spaces.merge_words,
                WORDS_RANGE,
            ),
            (
                "neighbors_shown",
                self.neighbors_shown,
                &mut spaces.neighbors_shown,
                NEIGHBORS_SHOWN_RANGE,
            ),
        ] {
            *value = group.count(key, written, *value, allowed).value;
        }
    }
}

impl DiffConfig {
    fn check(&self, group: &mut Group<'_>, diff: &mut DiffSettings) {
        let mut group = group.group("diff");
        for (key, written, value, allowed) in [
            (
                "context",
                self.context,
                &mut diff.context,
                DIFF_CONTEXT_RANGE,
            ),
            (
                "fold_from",
                self.fold_from,
                &mut diff.fold_from,
                FOLD_FROM_RANGE,
            ),
            (
                "whole_from",
                self.whole_from,
                &mut diff.whole_from,
                WORDS_RANGE,
            ),
        ] {
            *value = group.count(key, written, *value, allowed).value;
        }
    }
}

impl Default for SpaceLimits {
    fn default() -> Self {
        Self {
            home_pins: 100,
            home_widgets: 50,
            home_filter_values: 50,
            changes_grouped_within: Duration::from_secs(30 * 60),
            knowledge_map_lines: 200,
            knowledge_snippet_characters: 160,
            merge_words: 2_000,
            old_names_kept: DEFAULT_OLD_NAMES_KEPT,
            neighbors_shown: 60,
            change_bars: 5,
            diff: DiffSettings::default(),
        }
    }
}

impl Default for DiffSettings {
    fn default() -> Self {
        Self {
            context: 4,
            fold_from: 8,
            whole_from: 200,
        }
    }
}

const DEFAULT_OLD_NAMES_KEPT: NonZeroU32 = NonZeroU32::MIN.saturating_add(9);
const HOME_PINS_RANGE: RangeInclusive<usize> = 1..=500;
const HOME_LIST_RANGE: RangeInclusive<usize> = 1..=200;
const HOME_WIDGETS_RANGE: RangeInclusive<usize> = 6..=200;
const CHANGES_GROUPED_WITHIN_RANGE: RangeInclusive<Duration> =
    Duration::from_secs(60)..=Duration::from_secs(24 * 3_600);
const KNOWLEDGE_MAP_LINES_RANGE: RangeInclusive<usize> = 20..=2_000;
const WORDS_RANGE: RangeInclusive<usize> = 100..=10_000;
const OLD_NAMES_KEPT_RANGE: RangeInclusive<u32> = 1..=100;
const NEIGHBORS_SHOWN_RANGE: RangeInclusive<usize> = 10..=500;
const CHANGE_BARS_RANGE: RangeInclusive<u8> = 1..=8;
const DIFF_CONTEXT_RANGE: RangeInclusive<usize> = 0..=50;
const FOLD_FROM_RANGE: RangeInclusive<usize> = 1..=100;
