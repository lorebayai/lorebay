use lorebay_types::{HiddenTextKind, TextHiddenKind, character_hidden_runs, hidden_chars};
use unicode_general_category::{GeneralCategory, get_general_category};

fn strip(text: &str) -> String {
    let mut out = text.to_owned();
    let ranges: Vec<_> = hidden_chars(text).map(|(range, _)| range).collect();
    for range in ranges.into_iter().rev() {
        out.replace_range(range, "");
    }
    out
}

#[test]
fn hidden_chars_matches_ranges_and_keeps_visible_sequences() {
    for (name, input, expected) in CASES {
        assert_eq!(strip(input), expected, "{name}");
    }
    assert_eq!(
        hidden_chars("\u{202E}\u{E0041}")
            .map(|(_, k)| k)
            .collect::<Vec<_>>(),
        vec![HiddenTextKind::BidiControl, HiddenTextKind::ZeroWidth]
    );
    let exposed = character_hidden_runs("Ship<!-->\u{FE00}<!-->\u{FE01}<!-->\u{FE02}");
    assert_eq!(
        exposed
            .iter()
            .filter(|run| run.kind == TextHiddenKind::ZeroWidth)
            .count(),
        3
    );
    assert_eq!(
        exposed
            .iter()
            .filter(|run| run.kind == TextHiddenKind::HtmlComment)
            .count(),
        3
    );
    let many = format!("{}<!-->\u{FE00}", "a\u{200B}".repeat(5_000));
    let many_runs = character_hidden_runs(&many);
    assert_eq!(
        many_runs
            .iter()
            .filter(|run| run.kind == TextHiddenKind::ZeroWidth)
            .count(),
        5_001
    );
    assert_eq!(
        many_runs
            .iter()
            .filter(|run| run.kind == TextHiddenKind::HtmlComment)
            .count(),
        1
    );
    assert_format_chars_hidden();
}

const CASES: [(&str, &str, &str); 25] = [
    ("tag chars", "a\u{E0000}\u{E0041}\u{E007F}b", "ab"),
    (
        "non-GB flag tags",
        "x\u{1F3F4}\u{E0075}\u{E0073}\u{E007F}y",
        "x\u{1F3F4}y",
    ),
    (
        "England flag",
        "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
        "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
    ),
    (
        "Scotland flag",
        "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
        "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
    ),
    (
        "Wales flag",
        "\u{1F3F4}\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}",
        "\u{1F3F4}\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}",
    ),
    ("stray VS", "a\u{FE00}\u{FE0F}b", "ab"),
    (
        "double emoji VS",
        "\u{2764}\u{FE0F}\u{FE0F}",
        "\u{2764}\u{FE0F}",
    ),
    ("stray Han IVS", "a\u{E0100}b", "ab"),
    ("Japanese name IVS", "葛\u{E0100}\u{E0101}", "葛\u{E0100}"),
    (
        "standardized CJK VS",
        "\u{4E3D}\u{FE00}\u{FE01}",
        "\u{4E3D}\u{FE00}",
    ),
    (
        "joiner and stray VS",
        "\u{1F468}\u{200D}\u{FE0F}",
        "\u{1F468}",
    ),
    (
        "stray VS before joiner",
        "a\u{FE0F}\u{200D}\u{1F525}",
        "a\u{1F525}",
    ),
    ("keycap emoji", "1\u{FE0F}\u{20E3}", "1\u{FE0F}\u{20E3}"),
    (
        "other format chars",
        "a\u{2061}\u{2064}\u{206A}\u{206F}\u{180E}\u{FFF9}\u{FFFB}b",
        "ab",
    ),
    ("more format chars", "a\u{13430}\u{1BCA0}\u{1D173}b", "ab"),
    (
        "visible prepended concatenation marks",
        "\u{0601}\u{0661}\u{0664}\u{0664}\u{0667}\u{06DD}\u{070F}\u{0890}\u{08E2}\u{110BD}\u{110CD}",
        "\u{0601}\u{0661}\u{0664}\u{0664}\u{0667}\u{06DD}\u{070F}\u{0890}\u{08E2}\u{110BD}\u{110CD}",
    ),
    ("plane 14 unassigned", "a\u{E0080}\u{E01F0}\u{EFFFF}b", "ab"),
    ("soft hyphen kept", "co\u{00AD}op", "co\u{00AD}op"),
    (
        "soft hyphen stripped",
        "\u{00AD}a\u{00AD} 1\u{00AD}2",
        "a 12",
    ),
    ("ordinary emoji", "😀🔥", "😀🔥"),
    (
        "family emoji",
        "👨\u{200D}👩\u{200D}👧\u{200D}👦",
        "👨\u{200D}👩\u{200D}👧\u{200D}👦",
    ),
    ("Persian ZWNJ", "می\u{200C}خواهم", "می\u{200C}خواهم"),
    ("Hindi ZWJ", "क\u{094D}\u{200D}ष", "क\u{094D}\u{200D}ष"),
    (
        "marks tabs newlines",
        "\u{200E}\u{200F}\u{061C}a\tb\nc\rd",
        "\u{200E}\u{200F}\u{061C}a\tb\nc\rd",
    ),
    ("leading BOM", "\u{FEFF}hi\u{FEFF}!", "\u{FEFF}hi!"),
];

fn assert_format_chars_hidden() {
    // Every Format character except kept marks, joiners, soft hyphen, leading BOM and visible PCM signs is hidden.
    for ch in '\0'..=char::MAX {
        if get_general_category(ch) == GeneralCategory::Format
            && !matches!(
                ch,
                '\u{00AD}'
                    | '\u{0600}'..='\u{0605}'
                    | '\u{061C}'
                    | '\u{06DD}'
                    | '\u{070F}'
                    | '\u{0890}'..='\u{0891}'
                    | '\u{08E2}'
                    | '\u{200C}'
                    | '\u{200D}'
                    | '\u{200E}'
                    | '\u{200F}'
                    | '\u{FEFF}'
                    | '\u{110BD}'
                    | '\u{110CD}'
            )
        {
            let sample = format!("x{ch}y");
            assert_eq!(strip(&sample), "xy", "U+{:04X}", ch as u32);
        }
    }
}
