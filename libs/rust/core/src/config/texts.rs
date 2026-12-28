use lorebay_config::Group;
use serde::Deserialize;
use typed_builder::TypedBuilder;

/// Character limits for task, goal and request texts, as written.
#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct TextsConfig {
    pub title: Option<i64>,
    pub note: Option<i64>,
    pub advanced: AdvancedTextsConfig,
}

#[derive(Clone, Debug, Default, Deserialize, TypedBuilder)]
#[serde(default)]
#[builder(field_defaults(default = Default::default(), setter(into)))]
pub struct AdvancedTextsConfig {
    pub reason: Option<i64>,
    pub brief: Option<i64>,
    pub passage: Option<i64>,
    pub unit: Option<i64>,
}

/// Character limits applied after cleaning text, only when it changes.
#[derive(Clone, Debug, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TextSettings {
    #[builder(default = 200)]
    pub title: usize,
    #[builder(default = 20_000)]
    pub note: usize,
    #[builder(default = 2_000)]
    pub reason: usize,
    #[builder(default = 4_000)]
    pub brief: usize,
    #[builder(default = 300)]
    pub passage: usize,
    #[builder(default = 32)]
    pub unit: usize,
}

impl Default for TextSettings {
    fn default() -> Self {
        Self::builder().build()
    }
}

impl TextsConfig {
    pub fn check(&self, group: &mut Group<'_>) -> TextSettings {
        let mut settings = TextSettings::default();
        group.counts([
            ("title", self.title, &mut settings.title, 20..=1_000),
            ("note", self.note, &mut settings.note, 20..=100_000),
        ]);
        group.group("advanced").counts([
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
                "passage",
                self.advanced.passage,
                &mut settings.passage,
                20..=1_000,
            ),
            ("unit", self.advanced.unit, &mut settings.unit, 8..=100),
        ]);
        settings
    }
}
