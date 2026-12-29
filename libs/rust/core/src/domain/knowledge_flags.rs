use chrono::NaiveDate;
use lorebay_messages::{Value, message};
use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;

use super::space_access::SpaceRole;
use crate::messages;

/// Health flag codes ordered from most severe to least severe.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd, Hash, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "variants are ordered by severity: change_waiting, broken_link, review_date_passed, changed_since_marked_up_to_date, orphaned, unused"
)]
pub enum KnowledgeFlagCode {
    ChangeWaiting,
    BrokenLink,
    ReviewDatePassed,
    ChangedSinceMarkedUpToDate,
    Orphaned,
    Unused,
}

impl KnowledgeFlagCode {
    pub const ALL: [Self; 6] = [
        Self::ChangeWaiting,
        Self::BrokenLink,
        Self::ReviewDatePassed,
        Self::ChangedSinceMarkedUpToDate,
        Self::Orphaned,
        Self::Unused,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChangeWaiting => "change_waiting",
            Self::BrokenLink => "broken_link",
            Self::ReviewDatePassed => "review_date_passed",
            Self::ChangedSinceMarkedUpToDate => "changed_since_marked_up_to_date",
            Self::Orphaned => "orphaned",
            Self::Unused => "unused",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "change_waiting" => Some(Self::ChangeWaiting),
            "broken_link" => Some(Self::BrokenLink),
            "review_date_passed" => Some(Self::ReviewDatePassed),
            "changed_since_marked_up_to_date" => Some(Self::ChangedSinceMarkedUpToDate),
            "orphaned" => Some(Self::Orphaned),
            "unused" => Some(Self::Unused),
            _ => None,
        }
    }

    pub const fn rank(self) -> usize {
        match self {
            Self::ChangeWaiting => 0,
            Self::BrokenLink => 1,
            Self::ReviewDatePassed => 2,
            Self::ChangedSinceMarkedUpToDate => 3,
            Self::Orphaned => 4,
            Self::Unused => 5,
        }
    }

    pub const fn is_drift(self) -> bool {
        matches!(
            self,
            Self::ChangedSinceMarkedUpToDate | Self::Orphaned | Self::Unused
        )
    }

    pub const fn visible_to(self, role: SpaceRole) -> bool {
        !matches!(role, SpaceRole::Viewer) || !self.is_drift()
    }
}

/// One flag carried by a Knowledge entry, with its wording and optional count.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct KnowledgeFlag {
    pub flag: KnowledgeFlagCode,
    #[builder(default = None)]
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<u64>,
    pub label: String,
}

/// Inputs used to derive one entry's flags consistently across Health and entry reads.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct FlagInputs {
    pub open_proposals: u64,
    pub broken_links: u64,
    pub review_date_passed: Option<NaiveDate>,
    pub second_party_reviewed: bool,
    pub nested: bool,
    pub inbound_links: u64,
    pub unused: bool,
}

/// Returns true when a review date is strictly before `today_utc` and has neither a change
/// nor a matching mark for that assignment on or after the review date.
pub(super) fn review_passed(
    date: NaiveDate,
    today_utc: NaiveDate,
    changed_day: Option<NaiveDate>,
    marked_on_or_after: bool,
) -> bool {
    if date >= today_utc {
        return false;
    }
    if changed_day.is_some_and(|day| day >= date) {
        return false;
    }
    !marked_on_or_after
}

/// Builds every flag raised by `inputs` in severity order.
pub(super) fn derive_flags(inputs: FlagInputs, role: SpaceRole) -> Vec<KnowledgeFlag> {
    let mut flags = derive_entry_flags(inputs);
    if !inputs.second_party_reviewed
        && KnowledgeFlagCode::ChangedSinceMarkedUpToDate.visible_to(role)
    {
        flags.push(plain_flag(PlainFlag::ChangedSinceMarkedUpToDate));
    }
    if inputs.nested && inputs.inbound_links == 0 && KnowledgeFlagCode::Orphaned.visible_to(role) {
        flags.push(plain_flag(PlainFlag::Orphaned));
    }
    if inputs.unused && KnowledgeFlagCode::Unused.visible_to(role) {
        flags.push(plain_flag(PlainFlag::Unused));
    }
    flags
}

/// Builds the everyone-visible flags returned on `get_knowledge`.
pub(super) fn derive_entry_flags(inputs: FlagInputs) -> Vec<KnowledgeFlag> {
    let mut flags = Vec::new();
    if inputs.open_proposals > 0 {
        flags.push(counted_flag(
            CountedFlag::ChangeWaiting,
            inputs.open_proposals,
        ));
    }
    if inputs.broken_links > 0 {
        flags.push(counted_flag(CountedFlag::BrokenLink, inputs.broken_links));
    }
    if let Some(date) = inputs.review_date_passed {
        flags.push(review_date_flag(date));
    }
    flags
}

enum CountedFlag {
    BrokenLink,
    ChangeWaiting,
}

enum PlainFlag {
    ChangedSinceMarkedUpToDate,
    Orphaned,
    Unused,
}

fn review_date_flag(date: NaiveDate) -> KnowledgeFlag {
    let formatted = date.format("%b %-d").to_string();
    KnowledgeFlag {
        flag: KnowledgeFlagCode::ReviewDatePassed,
        count: None,
        label: message!(
            messages,
            "knowledge-flag-review-date-passed",
            date = Value::Text(formatted),
        )
        .english(),
    }
}

fn counted_flag(kind: CountedFlag, count: u64) -> KnowledgeFlag {
    let value = Value::Count(i64::try_from(count).unwrap_or(i64::MAX));
    let (flag, label) = match kind {
        CountedFlag::ChangeWaiting => (
            KnowledgeFlagCode::ChangeWaiting,
            message!(messages, "knowledge-flag-change-waiting", count = value),
        ),
        CountedFlag::BrokenLink => (
            KnowledgeFlagCode::BrokenLink,
            message!(messages, "knowledge-flag-broken-link", count = value),
        ),
    };
    KnowledgeFlag {
        flag,
        count: Some(count),
        label: label.english(),
    }
}

fn plain_flag(kind: PlainFlag) -> KnowledgeFlag {
    let (flag, label) = match kind {
        PlainFlag::ChangedSinceMarkedUpToDate => (
            KnowledgeFlagCode::ChangedSinceMarkedUpToDate,
            message!(messages, "knowledge-flag-changed-since-marked-up-to-date"),
        ),
        PlainFlag::Orphaned => (
            KnowledgeFlagCode::Orphaned,
            message!(messages, "knowledge-flag-orphaned"),
        ),
        PlainFlag::Unused => (
            KnowledgeFlagCode::Unused,
            message!(messages, "knowledge-flag-unused"),
        ),
    };
    KnowledgeFlag {
        flag,
        count: None,
        label: label.english(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_passed_respects_day_change_and_mark() {
        let nov1 = NaiveDate::from_ymd_opt(2026, 11, 1).expect("valid date");
        let nov2 = NaiveDate::from_ymd_opt(2026, 11, 2).expect("valid date");
        assert!(!review_passed(nov1, nov1, None, false));
        assert!(review_passed(nov1, nov2, None, false));
        assert!(!review_passed(nov1, nov2, None, true));
        assert!(!review_passed(nov1, nov2, Some(nov1), false));
        assert!(review_passed(
            nov1,
            nov2,
            Some(NaiveDate::from_ymd_opt(2026, 10, 31).expect("valid date")),
            false,
        ));
    }
}
