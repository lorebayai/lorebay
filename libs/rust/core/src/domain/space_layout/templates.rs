use super::LayoutWidget;
use crate::HomeFilters;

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
            ("feed", "s"),
            ("latest_results", "l"),
        ],
    ),
    (
        "operations",
        &[
            ("at_work_now", "l"),
            ("goals", "m"),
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

/// A template's widgets in order, without instance IDs; `None` for an unknown code.
pub(super) fn widgets(code: &str) -> Option<Vec<LayoutWidget>> {
    let (_, widgets) = TEMPLATES.iter().find(|(key, _)| *key == code)?;
    let widget = |&(kind, size): &(&str, &str)| LayoutWidget {
        instance_id: None,
        kind: kind.to_owned(),
        size: size.to_owned(),
        filters: HomeFilters::new(),
    };
    Some(widgets.iter().map(widget).collect())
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
