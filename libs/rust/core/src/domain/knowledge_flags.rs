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
    reason = "variants are ordered by severity: change_waiting, broken_link, review_date_passed, changed_since_marked_up_to_date, orphaned"
)]
pub enum KnowledgeFlagCode {
    ChangeWaiting,
    BrokenLink,
    ReviewDatePassed,
    ChangedSinceMarkedUpToDate,
    Orphaned,
}

impl KnowledgeFlagCode {
    pub const ALL: [Self; 5] = [
        Self::ChangeWaiting,
        Self::BrokenLink,
        Self::ReviewDatePassed,
        Self::ChangedSinceMarkedUpToDate,
        Self::Orphaned,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ChangeWaiting => "change_waiting",
            Self::BrokenLink => "broken_link",
            Self::ReviewDatePassed => "review_date_passed",
            Self::ChangedSinceMarkedUpToDate => "changed_since_marked_up_to_date",
            Self::Orphaned => "orphaned",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "change_waiting" => Some(Self::ChangeWaiting),
            "broken_link" => Some(Self::BrokenLink),
            "review_date_passed" => Some(Self::ReviewDatePassed),
            "changed_since_marked_up_to_date" => Some(Self::ChangedSinceMarkedUpToDate),
            "orphaned" => Some(Self::Orphaned),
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
        }
    }

    pub const fn is_drift(self) -> bool {
        matches!(self, Self::ChangedSinceMarkedUpToDate | Self::Orphaned)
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
    pub second_party_reviewed: bool,
    pub nested: bool,
    pub inbound_links: u64,
}

/// Builds every flag raised by `inputs` in severity order.
pub(super) fn derive_flags(inputs: FlagInputs, role: SpaceRole) -> Vec<KnowledgeFlag> {
    let mut flags = Vec::new();
    if inputs.open_proposals > 0 {
        flags.push(counted_flag(
            KnowledgeFlagCode::ChangeWaiting,
            inputs.open_proposals,
        ));
    }
    if inputs.broken_links > 0 {
        flags.push(counted_flag(
            KnowledgeFlagCode::BrokenLink,
            inputs.broken_links,
        ));
    }
    if !inputs.second_party_reviewed
        && KnowledgeFlagCode::ChangedSinceMarkedUpToDate.visible_to(role)
    {
        flags.push(plain_flag(KnowledgeFlagCode::ChangedSinceMarkedUpToDate));
    }
    if inputs.nested && inputs.inbound_links == 0 && KnowledgeFlagCode::Orphaned.visible_to(role) {
        flags.push(plain_flag(KnowledgeFlagCode::Orphaned));
    }
    flags
}

/// Builds the everyone-visible flags returned on `get_knowledge`.
pub(super) fn derive_entry_flags(inputs: FlagInputs) -> Vec<KnowledgeFlag> {
    let mut flags = Vec::new();
    if inputs.open_proposals > 0 {
        flags.push(counted_flag(
            KnowledgeFlagCode::ChangeWaiting,
            inputs.open_proposals,
        ));
    }
    if inputs.broken_links > 0 {
        flags.push(counted_flag(
            KnowledgeFlagCode::BrokenLink,
            inputs.broken_links,
        ));
    }
    flags
}

fn counted_flag(code: KnowledgeFlagCode, count: u64) -> KnowledgeFlag {
    let value = Value::Count(i64::try_from(count).unwrap_or(i64::MAX));
    let label = match code {
        KnowledgeFlagCode::ChangeWaiting => {
            message!(messages, "knowledge-flag-change-waiting", count = value)
        }
        KnowledgeFlagCode::BrokenLink => {
            message!(messages, "knowledge-flag-broken-link", count = value)
        }
        _ => unreachable!("only change_waiting and broken_link carry a count"),
    }
    .english();
    KnowledgeFlag {
        flag: code,
        count: Some(count),
        label,
    }
}

fn plain_flag(code: KnowledgeFlagCode) -> KnowledgeFlag {
    let label = match code {
        KnowledgeFlagCode::ChangedSinceMarkedUpToDate => {
            message!(messages, "knowledge-flag-changed-since-marked-up-to-date")
        }
        KnowledgeFlagCode::Orphaned => message!(messages, "knowledge-flag-orphaned"),
        _ => unreachable!("unexpected plain flag"),
    }
    .english();
    KnowledgeFlag {
        flag: code,
        count: None,
        label,
    }
}
