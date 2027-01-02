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
const MAX_FILTER_LENGTH: usize = 100;

// The product's `space` filter is the widget's `spaces`.
const HOME_KINDS: &[(&str, &[&str])] = &[
    ("waiting_on_you", &["spaces", "kind"]),
    ("asked_by_you", &["spaces", "agent"]),
    ("this_week", &["spaces", "goals_or_requests"]),
    ("my_goals", &["spaces", "health", "state"]),
    ("done_lately", &["spaces", "goals_or_results"]),
    ("latest_results", &[]),
    ("my_agents", &["status", "spaces", "vendor", "connection"]),
    ("live_now", &["spaces", "agent", "goal"]),
    ("agent_spend", &["goal", "vendor"]),
    ("since_you_looked", &["spaces", "kind"]),
    ("feed", &["spaces", "goal", "agent", "kind"]),
    (
        "knowledge_to_review",
        &["spaces", "waiting_on_you_or_you_can_also_decide", "flag"],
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

pub(in crate::domain) enum WidgetLocation {
    Home,
    HomeFromSpace,
    Overview,
}

/// Whether the gallery offers this kind, size and filters.
pub(in crate::domain) fn offers(
    host: &WidgetKinds,
    (kind, size, location): (&str, &str, WidgetLocation),
    (filters, most_values): (&HomeFilters, usize),
) -> Result<(), &'static str> {
    let find = |table: &'static [(&str, &[&str])]| {
        table
            .iter()
            .find(|(code, _)| *code == kind)
            .map(|(_, filters)| (SIZES, *filters))
    };
    let hosted = || {
        host.0
            .iter()
            .find(|entry| entry.kind == kind)
            .map(|entry| (entry.sizes, entry.filters))
    };
    let found = match location {
        WidgetLocation::Home => find(HOME_KINDS).or_else(hosted),
        WidgetLocation::HomeFromSpace if kind == "storage" => Some((SIZES, &[][..])),
        WidgetLocation::HomeFromSpace | WidgetLocation::Overview => find(OVERVIEW_KINDS),
    };
    let (sizes, codes) = found.ok_or("kind")?;
    if !SIZES.contains(&size) || !sizes.contains(&size) {
        return Err("size");
    }
    let fits = |(code, values): (&String, &Vec<String>)| {
        codes.contains(&code.as_str())
            && values.len() <= most_values
            && values.iter().all(|value| {
                !value.trim().is_empty()
                    && value.chars().count() <= MAX_FILTER_LENGTH
                    && !value.contains('\0')
            })
    };
    filters.iter().all(fits).then_some(()).ok_or("filters")
}

/// Whether `code` names a widget kind, as a gallery suggestion does.
pub(super) fn is_kind(host: &WidgetKinds, code: &str) -> bool {
    HOME_KINDS.iter().any(|(kind, _)| *kind == code)
        || host.0.iter().any(|entry| entry.kind == code)
}
