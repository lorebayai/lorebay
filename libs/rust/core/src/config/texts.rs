use lorebay_config::{Checked, Group, SizeText};
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// Length limits for server texts, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct TextsConfig {
    pub title: Option<i64>,
    pub note: Option<i64>,
    pub knowledge_entry: Option<i64>,
    pub rules: Option<i64>,
    pub advanced: AdvancedTextsConfig,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AdvancedTextsConfig {
    pub name: Option<i64>,
    pub about: Option<i64>,
    pub summary: Option<i64>,
    /// Greatest suggestion length, 1 to 2,000 characters; 2,000 by default.
    pub suggestion: Option<i64>,
    pub reason: Option<i64>,
    pub brief: Option<i64>,
    pub comment: Option<i64>,
    pub personal_context: Option<i64>,
    pub knowledge_path: Option<i64>,
    pub link: LinkTextsConfig,
    pub passage: Option<i64>,
    pub unit: Option<i64>,
    pub search: Option<i64>,
    pub cut: CutTextsConfig,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct LinkTextsConfig {
    pub address: Option<SizeText>,
    pub detail: Option<SizeText>,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct CutTextsConfig {
    pub title: Option<i64>,
    pub label: Option<i64>,
}

/// Length limits applied after cleaning text, only when it changes.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TextSettings {
    #[builder(default = 200)]
    pub title: usize,
    #[builder(default = 20_000)]
    pub note: usize,
    #[builder(default = 50_000)]
    pub knowledge_entry: usize,
    #[builder(default = 10_000)]
    pub rules: usize,
    #[builder(default = 100)]
    pub name: usize,
    #[builder(default = 120)]
    pub about: usize,
    #[builder(default = 500)]
    pub summary: usize,
    #[builder(default = 2_000)]
    pub suggestion: usize,
    #[builder(default = 2_000)]
    pub reason: usize,
    #[builder(default = 4_000)]
    pub brief: usize,
    #[builder(default = 5_000)]
    pub comment: usize,
    #[builder(default = 2_000)]
    pub personal_context: usize,
    #[builder(default = 200)]
    pub knowledge_path: usize,
    #[builder(default = 2_048)]
    pub link_address: usize,
    #[builder(default = 255)]
    pub link_detail: usize,
    #[builder(default = 300)]
    pub passage: usize,
    #[builder(default = 32)]
    pub unit: usize,
    #[builder(default = 200)]
    pub search: usize,
    #[builder(default = 200)]
    pub cut_title: usize,
    #[builder(default = 60)]
    pub cut_label: usize,
}

impl Default for TextSettings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl TextsConfig {
    pub fn check(&self, group: &mut Group<'_>) -> (TextSettings, Checked<usize>) {
        let mut settings = TextSettings::default();
        let title = group.count("title", self.title, settings.title, 20..=1_000);
        settings.title = title.value;
        group.counts([
            ("note", self.note, &mut settings.note, 20..=100_000),
            (
                "knowledge_entry",
                self.knowledge_entry,
                &mut settings.knowledge_entry,
                20..=100_000,
            ),
            ("rules", self.rules, &mut settings.rules, 1_000..=100_000),
        ]);
        let mut advanced = group.group("advanced");
        let name = self.check_advanced(&mut advanced, &mut settings);
        advanced.counts([(
            "search",
            self.advanced.search,
            &mut settings.search,
            20..=1_000,
        )]);
        let mut cut = advanced.group("cut");
        let cut_title = cut.count(
            "title",
            self.advanced.cut.title,
            200.min(title.value),
            20..=1_000,
        );
        cut.at_most(&cut_title, &title);
        settings.cut_title = cut_title.value;
        cut.counts([(
            "label",
            self.advanced.cut.label,
            &mut settings.cut_label,
            20..=1_000,
        )]);
        (settings, name)
    }

    fn check_advanced(
        &self,
        advanced: &mut Group<'_>,
        settings: &mut TextSettings,
    ) -> Checked<usize> {
        let name = advanced.count("name", self.advanced.name, settings.name, 20..=500);
        settings.name = name.value;
        advanced.counts([
            (
                "about",
                self.advanced.about,
                &mut settings.about,
                20..=1_000,
            ),
            (
                "summary",
                self.advanced.summary,
                &mut settings.summary,
                20..=1_000,
            ),
            (
                "reason",
                self.advanced.reason,
                &mut settings.reason,
                200..=100_000,
            ),
            (
                "brief",
                self.advanced.brief,
                &mut settings.brief,
                20..=100_000,
            ),
            (
                "comment",
                self.advanced.comment,
                &mut settings.comment,
                20..=20_000,
            ),
            (
                "personal_context",
                self.advanced.personal_context,
                &mut settings.personal_context,
                20..=100_000,
            ),
            (
                "knowledge_path",
                self.advanced.knowledge_path,
                &mut settings.knowledge_path,
                20..=500,
            ),
            (
                "passage",
                self.advanced.passage,
                &mut settings.passage,
                20..=1_000,
            ),
            ("unit", self.advanced.unit, &mut settings.unit, 8..=100),
        ]);
        self.check_suggestion(advanced, settings);
        self.check_link(&mut advanced.group("link"), settings);
        name
    }

    fn check_suggestion(&self, group: &mut Group<'_>, settings: &mut TextSettings) {
        settings.suggestion = group
            .count(
                "suggestion",
                self.advanced.suggestion,
                settings.suggestion,
                1..=2_000,
            )
            .value;
    }

    fn check_link(&self, link: &mut Group<'_>, settings: &mut TextSettings) {
        let address = link
            .size(
                "address",
                self.advanced.link.address.as_ref(),
                settings.link_address as u64,
                256..=2_500,
            )
            .value;
        settings.link_address = usize::try_from(address).unwrap_or(settings.link_address);
        let detail = link
            .size(
                "detail",
                self.advanced.link.detail.as_ref(),
                settings.link_detail as u64,
                20..=1_000,
            )
            .value;
        settings.link_detail = usize::try_from(detail).unwrap_or(settings.link_detail);
    }
}

#[cfg(test)]
mod tests {
    use lorebay_config::Checks;

    use super::TextsConfig;

    #[test]
    fn title_cut_follows_valid_title_limit() {
        for (title, cut, expected) in [
            (100, None, Some(100)),
            (100, Some(101), None),
            (400, Some(50), Some(50)),
        ] {
            let mut config = TextsConfig {
                title: Some(title),
                ..Default::default()
            };
            config.advanced.cut.title = cut;
            let mut checks = Checks::new(Vec::new());
            let settings = config.check(&mut checks.root().group("texts")).0;
            match expected {
                Some(expected) => {
                    checks.finish().unwrap();
                    assert_eq!(settings.cut_title, expected);
                }
                None => assert!(
                    checks
                        .finish()
                        .unwrap_err()
                        .to_string()
                        .contains("texts.advanced.cut.title")
                ),
            }
        }
    }
}
