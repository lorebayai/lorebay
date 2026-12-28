use lorebay_types::Released;

use super::LayoutWidget;
use crate::{FIGURES_SURFACE, HomeFilters, RETURNED_FAILED_SURFACE};

pub(super) const BALANCED: &str = "balanced";

const TEMPLATES: &[(&str, &[(&str, &str)])] = &[
    (
        BALANCED,
        &[
            ("goals", "m"),
            ("deadlines", "s"),
            ("waiting_on_people", "m"),
            ("since_you_looked", "s"),
            ("at_work_now", "m"),
            ("feed", "s"),
        ],
    ),
    (
        "goal_push",
        &[
            ("goals", "l"),
            ("waiting_on_people", "m"),
            ("since_you_looked", "s"),
            ("deadlines", "m"),
            ("agent_spend", "s"),
            ("latest_results", "l"),
        ],
    ),
    (
        "operations",
        &[
            ("at_work_now", "l"),
            ("goals", "m"),
            ("returned_and_failed", "s"),
            ("agent_spend", "m"),
            ("latest_results", "s"),
        ],
    ),
    (
        "knowledge_hub",
        &[
            ("waiting_on_people", "m"),
            ("feed", "s"),
            ("pinned", "m"),
            ("latest_results", "s"),
        ],
    ),
    (
        "showcase",
        &[
            ("latest_results", "l"),
            ("goals", "m"),
            ("deadlines", "s"),
            ("feed", "l"),
        ],
    ),
];

/// A template's widgets in order for the released surfaces, without instance IDs; `None` for an unknown code.
pub(super) fn widgets(code: &str, released: &Released) -> Option<Vec<LayoutWidget>> {
    let (_, widgets) = TEMPLATES.iter().find(|(key, _)| *key == code)?;
    let figures = released.contains(FIGURES_SURFACE);
    let returned = figures && released.contains(RETURNED_FAILED_SURFACE);
    let list = widgets.iter().filter_map(|&(kind, size)| {
        let kind = match (code, kind) {
            ("goal_push", "agent_spend") if !figures => "feed",
            ("operations", "returned_and_failed" | "agent_spend") if !figures => return None,
            ("operations", "returned_and_failed") if !returned => "feed",
            _ => kind,
        };
        Some(LayoutWidget {
            instance_id: None,
            kind: kind.to_owned(),
            size: size.to_owned(),
            filters: HomeFilters::new(),
        })
    });
    Some(list.collect())
}

#[cfg(test)]
mod tests {
    use super::TEMPLATES;

    #[test]
    fn templates_have_maximum_of_six_widgets() {
        let largest = TEMPLATES.iter().map(|(_, widgets)| widgets.len()).max();
        assert_eq!(largest, Some(6));
    }
}
