use typed_builder::TypedBuilder;

use crate::{Catalogs, Locale};

/// The languages an account keeps.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct AccountLanguage {
    /// The person's choice; `None` is Automatic.
    pub language: Option<Locale>,
    /// The last browser language recorded on account creation or when choosing Automatic.
    pub language_detected: Option<Locale>,
}

impl Locale {
    /// The listed language a stored tag names, or `None` for any other.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let fixture = cfg!(feature = "fixture-locale").then_some(Self::FIXTURE);
        Self::listed()
            .into_iter()
            .chain(fixture)
            .find(|locale| locale.as_str() == tag)
    }
}

impl Catalogs {
    /// Sets the language of a person who has neither a choice nor a detected one.
    pub fn with_default(mut self, tag: &str) -> Self {
        self.default = Locale::from_tag(tag);
        self
    }

    /// The language to write to this account's person in: their choice, else the detected one,
    /// else the default, each only where offered, else English.
    pub fn pick(&self, account: &AccountLanguage) -> Locale {
        [account.language, account.language_detected, self.default]
            .into_iter()
            .flatten()
            .find(|locale| self.offered.contains(locale))
            .unwrap_or(Locale::ENGLISH)
    }
}

#[cfg(test)]
mod tests {
    use super::{AccountLanguage, Catalogs, Locale};

    #[test]
    fn pick_takes_choice_detected_default_then_english() {
        const CHINESE: Locale = Locale("zh-CN");
        const UNOFFERED: Locale = Locale("fr");
        let offered = vec![Locale::ENGLISH, CHINESE, Locale::FIXTURE];
        let cases = [
            (Some(CHINESE), Some(Locale::FIXTURE), "en", CHINESE),
            (None, Some(Locale::FIXTURE), "en", Locale::FIXTURE),
            (Some(UNOFFERED), Some(CHINESE), "en", CHINESE),
            (None, Some(UNOFFERED), "qaa", Locale::FIXTURE),
            (None, None, "fr", Locale::ENGLISH),
        ];
        for (language, language_detected, default, picked) in cases {
            let account = AccountLanguage {
                language,
                language_detected,
            };
            let mut catalogs = Catalogs::new(&[]).with_default(default);
            catalogs.offered.clone_from(&offered);

            assert_eq!(catalogs.pick(&account), picked, "{account:?} {default}");
        }

        let mut narrowed = Catalogs::new(&[]).with_default("qaa");
        narrowed.offered = vec![Locale::ENGLISH];
        assert_eq!(narrowed.pick(&AccountLanguage::default()), Locale::ENGLISH);
    }
}
