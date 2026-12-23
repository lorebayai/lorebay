use std::collections::BTreeMap;

use typed_builder::TypedBuilder;

/// A widget's filters as filter codes and their chosen values.
pub type HomeFilters = BTreeMap<String, Vec<String>>;

/// A widget kind a Host adds to Home's gallery.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct WidgetKindEntry {
    pub kind: &'static str,
    pub sizes: &'static [&'static str],
    pub filters: &'static [&'static str],
}

/// The Host's widget kinds.
#[derive(Clone, Debug, Default)]
pub struct WidgetKinds(Vec<WidgetKindEntry>);

impl From<Vec<WidgetKindEntry>> for WidgetKinds {
    fn from(kinds: Vec<WidgetKindEntry>) -> Self {
        Self(kinds)
    }
}

pub(super) const SIZES: &[&str] = &["s", "m", "l"];
const MAX_FILTER_VALUES: usize = 50;
const MAX_FILTER_LENGTH: usize = 100;

// Each `space` filter of the product is the widget's `spaces`, which every kind takes.
const HOME_KINDS: &[(&str, &[&str])] = &[
    ("waiting_on_you", &["kind"]),
    ("asked_by_you", &["agent"]),
    ("this_week", &["goals_or_requests"]),
    ("my_goals", &["health", "state"]),
    ("done_lately", &["goals_or_results"]),
    ("latest_results", &[]),
    ("my_agents", &["status", "vendor", "connection"]),
    ("live_now", &["agent", "goal"]),
    ("agent_spend", &["goal", "vendor"]),
    ("since_you_looked", &["kind"]),
    ("feed", &["goal", "agent", "kind"]),
    (
        "knowledge_to_review",
        &["waiting_on_you_or_you_can_also_decide", "flag"],
    ),
    ("pinned", &["kind"]),
    ("get_started", &[]),
    ("connected_tools", &["agent", "state"]),
];

const OVERVIEW_KINDS: &[(&str, &[&str])] = &[
    ("goals", &["health", "state"]),
    ("waiting_on_people", &["goal", "agent", "kind"]),
    ("at_work_now", &["goal", "vendor", "for"]),
    ("live_now", &["agent", "goal"]),
    ("latest_results", &[]),
    ("returned_and_failed", &[]),
    ("agent_spend", &["goal", "vendor"]),
    ("deadlines", &["goals_or_requests", "owner"]),
    ("since_you_looked", &["kind"]),
    ("feed", &["goal", "agent", "kind"]),
    ("knowledge_health", &["flag"]),
    ("pinned", &["kind"]),
];

/// Whether the gallery offers this kind, size and filters; a kind from a space's page takes that page's filters.
pub(super) fn offers(
    host: &WidgetKinds,
    (kind, size, from_space): (&str, &str, bool),
    filters: &HomeFilters,
) -> Result<(), &'static str> {
    let find = |table: &'static [(&str, &[&str])]| {
        table
            .iter()
            .find(|(code, _)| *code == kind)
            .map(|(_, filters)| (SIZES, *filters))
    };
    let (sizes, codes) = from_space
        .then(|| find(OVERVIEW_KINDS))
        .flatten()
        .or_else(|| find(HOME_KINDS))
        .or_else(|| {
            host.0
                .iter()
                .find(|entry| entry.kind == kind)
                .map(|entry| (entry.sizes, entry.filters))
        })
        .ok_or("kind")?;
    if !SIZES.contains(&size) || !sizes.contains(&size) {
        return Err("size");
    }
    let fits = |(code, values): (&String, &Vec<String>)| {
        (code == "spaces" || codes.contains(&code.as_str()))
            && values.len() <= MAX_FILTER_VALUES
            && values
                .iter()
                .all(|value| value.len() <= MAX_FILTER_LENGTH && !value.contains('\0'))
    };
    filters.iter().all(fits).then_some(()).ok_or("filters")
}

/// Whether `code` names a widget kind, as a gallery suggestion does.
pub(super) fn is_kind(host: &WidgetKinds, code: &str) -> bool {
    HOME_KINDS.iter().any(|(kind, _)| *kind == code)
        || host.0.iter().any(|entry| entry.kind == code)
}
