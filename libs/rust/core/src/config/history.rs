use std::time::Duration;

use lorebay_config::{Checked, DURATION_RANGE, DurationText, Group, LONGEST_KEPT};
use serde::Deserialize;
use typed_builder::TypedBuilder;

use super::Settings;

/// The `history` keys Core reads, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct HistoryConfig {
    /// How far back events, the Inbox and activity go, `1d` or more; `90d` by default.
    pub changes: Option<DurationText>,
    /// How far back "what changed since" reaches, `1s` to `changes`; the smaller of `14d` and `changes` by default.
    pub catch_up: Option<DurationText>,
}

impl HistoryConfig {
    /// Checks them through the `history` group and sets Core's numbers, returning the checked
    /// `changes`, which other keys follow.
    pub fn check(&self, group: &mut Group<'_>, settings: &mut Settings) -> Checked<Duration> {
        let changes = group.duration(
            "changes",
            self.changes.as_ref(),
            settings.changes_kept,
            SHORTEST_CHANGES..,
        );
        let catch_up = group.duration(
            "catch_up",
            self.catch_up.as_ref(),
            settings.catch_up.min(changes.value),
            *DURATION_RANGE.start()..,
        );
        group.at_most(&catch_up, &changes);
        settings.changes_kept = changes.value.min(LONGEST_KEPT);
        settings.catch_up = catch_up.value.min(LONGEST_KEPT);
        changes
    }
}

const SHORTEST_CHANGES: Duration = Duration::from_secs(86_400);
