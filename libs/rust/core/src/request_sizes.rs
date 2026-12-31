use typed_builder::TypedBuilder;

use crate::Settings;

/// JSON body sizes computed once from the texts and counts a server admits.
#[derive(Clone, Copy, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct RequestSizes {
    pub checkpoint: usize,
    pub finish: usize,
    pub task: usize,
    pub verdict: usize,
    pub goal: usize,
    pub round: usize,
    pub plan: usize,
    pub knowledge: usize,
    pub request: usize,
    pub comment: usize,
    pub personal_context: usize,
    pub file_start: usize,
    pub mcp: usize,
}

impl RequestSizes {
    /// Allows two JSON Unicode escapes per character and space for IDs and other fields.
    pub fn new(settings: &Settings, body_limit: usize) -> Self {
        let t = &settings.texts;
        let size = |characters: usize| (12 * characters + 64 * 1024).max(body_limit);
        let items = settings.tasks.goal_plan_items;
        let milestones = settings.tasks.goal_plan_milestones;
        let links = settings.tasks.links_per_task;
        let mut sizes = Self {
            checkpoint: size(6 * t.note + 2 * t.title),
            finish: size(8 * t.note + t.title + t.reason),
            task: (12 * (5 * t.note + 2 * t.title + t.brief + links * t.knowledge_path)
                + 64 * 1024
                + 40 * links)
                .max(body_limit),
            verdict: size(t.note + t.reason),
            goal: size(t.note + 2 * t.reason + t.title + 10 * (2 * t.reason + t.title)),
            round: size(2 * t.note + t.title),
            plan: (12 * (items * (t.brief + t.title) + milestones * t.title + t.reason)
                + 64 * 1024
                + 1024 * (items + milestones)
                + 40 * items * links)
                .max(body_limit),
            knowledge: size(t.knowledge_entry + 2 * t.knowledge_path + t.about + t.title + t.note),
            request: size(2 * t.note + 10 * (t.title + t.reason)),
            comment: size(3 * t.comment),
            personal_context: size(t.personal_context + t.about + t.knowledge_path),
            file_start: (6 * settings.files.inline_upload as usize + 64 * 1024).max(body_limit),
            mcp: 0,
        };
        sizes.mcp = [
            sizes.checkpoint,
            sizes.finish,
            sizes.task,
            sizes.verdict,
            sizes.goal,
            sizes.round,
            sizes.plan,
            sizes.knowledge,
            sizes.request,
            sizes.comment,
            sizes.personal_context,
            sizes.file_start,
        ]
        .into_iter()
        .max()
        .unwrap_or(body_limit);
        sizes
    }
}

#[cfg(test)]
mod tests {
    use super::RequestSizes;
    use crate::Settings;

    #[test]
    fn request_sizes_cover_configured_task_and_plan_links() {
        let defaults = RequestSizes::new(&Settings::default(), 1 << 20);
        assert!(defaults.plan <= 11 * 1024 * 1024, "{}", defaults.plan);

        let mut short = Settings::default();
        short.texts.title = 20;
        short.texts.note = 20;
        short.texts.brief = 20;
        let sizes = RequestSizes::new(&short, 64 * 1024);
        assert!(sizes.plan >= 200 * (100 * 39 + 100), "{}", sizes.plan);
        assert!(sizes.task >= 100 * 39 + 100 * 200, "{}", sizes.task);
    }
}
