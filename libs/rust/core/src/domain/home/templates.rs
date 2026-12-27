use serde::Serialize;
use typed_builder::TypedBuilder;
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TemplateWidget {
    pub kind: &'static str,
    pub size: &'static str,
}

#[derive(Clone, Copy, Debug, Serialize, ToSchema, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct HomeTemplate {
    pub key: &'static str,
    pub name: &'static str,
    pub job: &'static str,
    pub widgets: &'static [TemplateWidget],
}

const fn w(kind: &'static str, size: &'static str) -> TemplateWidget {
    TemplateWidget { kind, size }
}

pub(super) const BALANCED: &str = "balanced";
pub(super) const FOLLOW_ALONG: &str = "follow_along";

pub(super) const TEMPLATES: &[HomeTemplate] = &[
    HomeTemplate {
        key: BALANCED,
        name: "Balanced",
        job: "A bit of everything",
        widgets: &[
            w("waiting_on_you", "m"),
            w("my_goals", "m"),
            w("my_agents", "m"),
            w("since_you_looked", "s"),
            w("this_week", "s"),
            w("latest_results", "s"),
        ],
    },
    HomeTemplate {
        key: "decide",
        name: "Decide",
        job: "Focus on answers",
        widgets: &[
            w("waiting_on_you", "l"),
            w("this_week", "m"),
            w("since_you_looked", "s"),
            w("asked_by_you", "m"),
            w("latest_results", "s"),
        ],
    },
    HomeTemplate {
        key: "lead_goals",
        name: "Lead goals",
        job: "Track goals and budget",
        widgets: &[
            w("my_goals", "l"),
            w("waiting_on_you", "m"),
            w("since_you_looked", "s"),
            w("agent_spend", "m"),
            w("done_lately", "s"),
        ],
    },
    HomeTemplate {
        key: "run_agents",
        name: "Run agents",
        job: "Watch your agents work",
        widgets: &[
            w("my_agents", "l"),
            w("live_now", "m"),
            w("waiting_on_you", "s"),
            w("latest_results", "m"),
            w("agent_spend", "s"),
        ],
    },
    HomeTemplate {
        key: FOLLOW_ALONG,
        name: "Follow along",
        job: "Catch up at a glance",
        widgets: &[
            w("since_you_looked", "l"),
            w("latest_results", "m"),
            w("this_week", "s"),
            w("done_lately", "l"),
        ],
    },
];

pub(super) fn template(key: &str) -> Option<&'static HomeTemplate> {
    TEMPLATES.iter().find(|template| template.key == key)
}

#[cfg(test)]
mod tests {
    use super::TEMPLATES;

    #[test]
    fn templates_have_maximum_of_six_widgets() {
        let largest = TEMPLATES
            .iter()
            .map(|template| template.widgets.len())
            .max();
        assert_eq!(largest, Some(6));
    }
}
