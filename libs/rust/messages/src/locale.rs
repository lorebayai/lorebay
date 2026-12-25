use std::sync::LazyLock;

use icu_locale::{LanguageIdentifier, Locale as Tag, LocaleDirectionality, LocaleExpander};

/// A language answers are offered in, as its list spells it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Locale(pub(crate) &'static str);

impl Locale {
    /// The source language, and the fallback for a missing message.
    pub const ENGLISH: Self = Self("en");
    /// The language tests translate into.
    pub(crate) const FIXTURE: Self = Self("qaa");

    pub const fn as_str(self) -> &'static str {
        self.0
    }

    pub fn is_right_to_left(self) -> bool {
        self.0
            .parse::<Tag>()
            .is_ok_and(|tag| LocaleDirectionality::new_common().is_right_to_left(&tag.id))
    }

    /// The locales `locales.json` lists.
    pub(crate) fn listed() -> Vec<Self> {
        LISTED.iter().map(|tag| Self(tag)).collect()
    }
}

/// The offered locale that serves the best wanted tag, by the rule the web server picks a page's
/// language with.
pub(crate) fn negotiate<'a>(
    offered: &[Locale],
    accept_language: impl Iterator<Item = &'a str>,
    entries: usize,
) -> Option<Locale> {
    let mut wanted: Vec<(&str, f64)> = accept_language
        .flat_map(|value| value.split(','))
        .take(entries)
        .filter(|entry| entry.len() <= LONGEST_ENTRY_BYTES)
        .filter_map(accepted)
        .collect();
    if wanted.is_empty() {
        return None;
    }
    // The sort is stable, so tags of one weight keep their order.
    wanted.sort_by(|first, second| second.1.total_cmp(&first.1));
    let expander = LocaleExpander::new_common();
    let mut earlier = Vec::new();
    wanted
        .into_iter()
        .find_map(|(tag, _)| serving(offered, tag, &expander, &mut earlier))
}

// RFC 5646 §4.4.1 asks room for a 35-character tag; no real tag and weight comes near this.
const LONGEST_ENTRY_BYTES: usize = 100;

// The list the web reads its offered languages from.
static LISTED: LazyLock<Vec<String>> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../../locales.json")).unwrap_or_default()
});

/// The tag and weight of one entry that accepts a language.
fn accepted(entry: &str) -> Option<(&str, f64)> {
    let mut parts = entry.split(';').map(str::trim);
    let tag = parts.next()?;
    let weight = parts
        .filter_map(|part| part.split_once('='))
        .find(|(name, _)| name.trim_end().eq_ignore_ascii_case("q"))
        .map_or(Some(1.0), |(_, value)| value.trim().parse().ok())?;
    (!tag.is_empty() && tag != "*" && weight > 0.0 && weight <= 1.0).then_some((tag, weight))
}

fn serving(
    offered: &[Locale],
    tag: &str,
    expander: &LocaleExpander,
    earlier: &mut Vec<LanguageIdentifier>,
) -> Option<Locale> {
    // ICU4X reads `_` as `-`, which no language tag holds.
    if tag.contains('_') {
        return None;
    }
    let asked = tag.parse::<Tag>().ok()?.id;
    let bare = asked.script.is_none() && asked.region.is_none();
    let full = maximized(expander, asked);
    // Browsers send `zh-TW,zh`, and a bare `zh` alone would mean Simplified Chinese.
    let contradicted = bare
        && earlier
            .iter()
            .any(|other| other.language == full.language && other.script != full.script);
    earlier.push(full.clone());
    if contradicted {
        return None;
    }
    let same_script = |locale: &&Locale| {
        locale.0.parse::<Tag>().is_ok_and(|other| {
            let other = maximized(expander, other.id);
            other.language == full.language && other.script == full.script
        })
    };
    offered
        .iter()
        .find(|locale| locale.0.eq_ignore_ascii_case(tag))
        .or_else(|| offered.iter().find(same_script))
        .copied()
}

/// The identifier with its likely script and region.
fn maximized(expander: &LocaleExpander, mut id: LanguageIdentifier) -> LanguageIdentifier {
    expander.maximize(&mut id);
    id
}

#[cfg(test)]
mod tests {
    use super::{Locale, negotiate};

    #[test]
    fn accept_language_picks_offered_locale() {
        const OFFERED: [Locale; 2] = [Locale::ENGLISH, Locale("zh-CN")];
        let answer = |offered: &[Locale], header: &str| {
            negotiate(offered, [header].into_iter(), 10)
                .unwrap_or(Locale::ENGLISH)
                .as_str()
        };
        for header in ["", "en-GB", "fr, de", "zh-TW", "zh-TW, zh"] {
            assert_eq!(answer(&OFFERED, header), "en", "{header}");
        }
        for header in [
            "zh-TW,zh;q=0.9,en;q=0.8",
            "fr, zh-CN;q=0.8, en;q=0.9",
            "zh-CN;q=0, en",
            "zh-CN;q=2, en",
            "zh-CN;q=abc",
            "fr,fr,fr,fr,fr,fr,fr,fr,fr,fr,zh-CN",
        ] {
            assert_eq!(answer(&OFFERED, header), "en", "{header}");
        }
        for header in [
            "zh-CN",
            "ZH-cn",
            "zh",
            "zh-SG",
            "zh-Hans-HK",
            "zh-CN-u-nu-hanidec",
            "en_US, zh-CN",
            "x, , zh-CN",
            "*, zh-CN;q=0.5",
            "zh-HK, zh, zh-CN;q=0.5",
            "zh;q=0.9, zh-TW;q=0.8",
            "zh-TW;q=0.8, zh",
        ] {
            assert_eq!(answer(&OFFERED, header), "zh-CN", "{header}");
        }
        let long = format!("zh-CN-x{}", "-abcdefgh".repeat(12));
        assert_eq!(answer(&OFFERED, &long), "en");
        assert_eq!(answer(&[Locale::ENGLISH], "zh-CN, en"), "en");
    }

    #[test]
    fn right_to_left_detects_rtl_locales() {
        assert!(!Locale::ENGLISH.is_right_to_left());
        assert!(!Locale("zh-CN").is_right_to_left());
        assert!(Locale("ar").is_right_to_left());
    }
}
