use lorebay_types::{Released, Surface};

use super::LayoutWidget;
use crate::{
    FEED_SURFACE, FIGURES_SURFACE, HomeFilters, RETURNED_FAILED_SURFACE, SEEN_STATE_SURFACE,
};

const FILES_PAGE_SURFACE: Surface = Surface("files_page");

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
            ("knowledge_health", "l"),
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

fn operations_widgets(released: &Released) -> Vec<(&'static str, &'static str)> {
    let figures = released.contains(FIGURES_SURFACE);
    let returned = figures && released.contains(RETURNED_FAILED_SURFACE);
    let feed = released.contains(FEED_SURFACE);
    let files = released.contains(FILES_PAGE_SURFACE);
    let mut out = vec![("at_work_now", "l")];
    let mut feed_used = false;
    if returned {
        out.extend([("goals", "m"), ("returned_and_failed", "s")]);
    } else if figures && feed {
        out.extend([("goals", "m"), ("feed", "s")]);
        feed_used = true;
    } else if !figures && files {
        out.extend([("goals", "m"), ("latest_results", "s")]);
    } else {
        out.push(("goals", "l"));
    }
    if figures {
        out.push(("agent_spend", "m"));
        if files {
            out.push(("latest_results", "s"));
        } else if feed && !feed_used {
            out.push(("feed", "s"));
        } else {
            out.push(("deadlines", "s"));
        }
    }
    out
}

fn goal_push_widgets(released: &Released) -> Vec<(&'static str, &'static str)> {
    let figures = released.contains(FIGURES_SURFACE);
    let feed = released.contains(FEED_SURFACE);
    let seen = released.contains(SEEN_STATE_SURFACE);
    let files = released.contains(FILES_PAGE_SURFACE);
    let mut out = vec![("goals", "l")];
    if seen {
        out.extend([("waiting_on_people", "m"), ("since_you_looked", "s")]);
    } else {
        out.push(("waiting_on_people", "l"));
    }
    out.push(("deadlines", "m"));
    out.push(if figures {
        ("agent_spend", "s")
    } else if feed {
        ("feed", "s")
    } else {
        ("at_work_now", "s")
    });
    if files {
        out.push(("latest_results", "l"));
    }
    out
}

/// A template's widgets in order for the released surfaces, without instance IDs; `None` for an unknown code.
pub(super) fn widgets(code: &str, released: &Released) -> Option<Vec<LayoutWidget>> {
    let (_, widgets) = TEMPLATES.iter().find(|(key, _)| *key == code)?;
    let pairs: Vec<(&str, &str)> = match code {
        "operations" => operations_widgets(released),
        "goal_push" => goal_push_widgets(released),
        _ => widgets.to_vec(),
    };
    Some(
        pairs
            .into_iter()
            .map(|(kind, size)| LayoutWidget {
                instance_id: None,
                kind: kind.to_owned(),
                size: size.to_owned(),
                filters: HomeFilters::new(),
            })
            .collect(),
    )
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
