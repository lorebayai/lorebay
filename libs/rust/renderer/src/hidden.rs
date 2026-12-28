use lorebay_types::{TextHiddenKind, character_hidden_runs};

use crate::{ExtractedRun, HiddenKind};

/// The bidi controls, zero-width characters and HTML comments in `text`, as runs sorted by start, then end.
pub(crate) fn character_runs(text: &str) -> Vec<ExtractedRun> {
    character_hidden_runs(text)
        .into_iter()
        .map(|run| ExtractedRun {
            start: run.start,
            end: run.end,
            kind: match run.kind {
                TextHiddenKind::BackgroundColor => HiddenKind::BackgroundColor,
                TextHiddenKind::BidiControl => HiddenKind::BidiControl,
                TextHiddenKind::HiddenStyle => HiddenKind::HiddenStyle,
                TextHiddenKind::HtmlComment => HiddenKind::HtmlComment,
                TextHiddenKind::OffPage => HiddenKind::OffPage,
                TextHiddenKind::TinyFont => HiddenKind::TinyFont,
                TextHiddenKind::ZeroWidth => HiddenKind::ZeroWidth,
            },
        })
        .collect()
}

/// Adds a run of `kind` over `start..end`, extending the last run instead when it is of `kind` and ends at `start`.
pub(crate) fn push_merged(runs: &mut Vec<ExtractedRun>, start: u64, end: u64, kind: HiddenKind) {
    if let Some(last) = runs.last_mut()
        && last.kind == kind
        && last.end == start
    {
        last.end = end;
        return;
    }
    runs.push(ExtractedRun { start, end, kind });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rationale, the text, and the runs expected in it.
    type Case = (
        &'static str,
        &'static str,
        &'static [(u64, u64, HiddenKind)],
    );

    const CASES: [Case; 41] = [
        ("plain text hides nothing", "plain", &[]),
        ("a non-joiner between emoji stays", "👨\u{200C}👩", &[]),
        (
            "a right-to-left override reorders what follows it",
            "a\u{202E}b",
            &[(1, 4, HiddenKind::BidiControl)],
        ),
        (
            "adjacent isolates merge into one run",
            "\u{2066}\u{2069}",
            &[(0, 6, HiddenKind::BidiControl)],
        ),
        (
            "a zero-width space splits a word unseen",
            "a\u{200B}b",
            &[(1, 4, HiddenKind::ZeroWidth)],
        ),
        (
            "a word joiner inside the text is unseen",
            "a\u{2060}b",
            &[(1, 4, HiddenKind::ZeroWidth)],
        ),
        (
            "a zero-width space that starts the text is unseen",
            "\u{200B}lead",
            &[(0, 3, HiddenKind::ZeroWidth)],
        ),
        (
            "a word joiner that starts the text is unseen",
            "\u{2060}lead",
            &[(0, 3, HiddenKind::ZeroWidth)],
        ),
        (
            "a byte order mark that starts the text gives its encoding",
            "\u{FEFF}lead",
            &[],
        ),
        (
            "a byte order mark inside the text is unseen",
            "x\u{FEFF}y",
            &[(1, 4, HiddenKind::ZeroWidth)],
        ),
        (
            "a joiner between letters shapes the word",
            "ab\u{200D}cd",
            &[],
        ),
        (
            "a joiner between spaces joins nothing",
            "ab \u{200D} cd",
            &[(3, 6, HiddenKind::ZeroWidth)],
        ),
        (
            "a joiner between emoji makes one emoji",
            "\u{1F468}\u{200D}\u{1F469}",
            &[],
        ),
        (
            "a joiner before an emoji and its presentation selector makes one emoji",
            "\u{1F9D1}\u{200D}\u{2695}\u{FE0F}",
            &[],
        ),
        (
            "a joiner after an emoji's presentation selector makes one emoji",
            "\u{2764}\u{FE0F}\u{200D}\u{1F525}",
            &[],
        ),
        (
            "a joiner and stray presentation selector are hidden together",
            "\u{1F468}\u{200D}\u{FE0F}",
            &[(4, 10, HiddenKind::ZeroWidth)],
        ),
        (
            "a joiner before a black square keeps the black bird emoji",
            "\u{1F426}\u{200D}\u{2B1B}",
            &[],
        ),
        (
            "a joiner before a horizontal arrow keeps the shaking head emoji",
            "\u{1F642}\u{200D}\u{2194}\u{FE0F}",
            &[],
        ),
        (
            "a joiner before a vertical arrow keeps the nodding head emoji",
            "\u{1F642}\u{200D}\u{2195}\u{FE0F}",
            &[],
        ),
        (
            "a non-joiner that starts the text joins nothing",
            "\u{200C}start",
            &[(0, 3, HiddenKind::ZeroWidth)],
        ),
        (
            "a joiner before a combining mark stays in the word",
            "a\u{200D}\u{0301}",
            &[],
        ),
        (
            "a joiner after a Devanagari virama makes a half form",
            "\u{0915}\u{094D}\u{200D}\u{0937}",
            &[],
        ),
        (
            "a non-joiner after a Devanagari virama shows the virama",
            "\u{0915}\u{094D}\u{200C}\u{0937}",
            &[],
        ),
        (
            "a joiner after a Malayalam virama makes a chillu before a space",
            "\u{0D05}\u{0D35}\u{0D28}\u{0D4D}\u{200D} \u{0D35}\u{0D28}\u{0D4D}\u{0D28}\u{0D41}",
            &[],
        ),
        (
            "a joiner after a Malayalam virama makes a chillu at the text's end",
            "\u{0D05}\u{0D35}\u{0D28}\u{0D4D}\u{200D}",
            &[],
        ),
        (
            "a non-joiner inside a Persian word keeps its letters apart",
            "\u{0645}\u{06CC}\u{200C}\u{062E}\u{0648}\u{0627}\u{0647}\u{0645}",
            &[],
        ),
        (
            "a joiner after a combining mark on a space joins nothing",
            "x \u{0301}\u{200D} y",
            &[(4, 7, HiddenKind::ZeroWidth)],
        ),
        (
            "a joiner after a combining mark on nothing joins nothing",
            "\u{0301}\u{200D}",
            &[(2, 5, HiddenKind::ZeroWidth)],
        ),
        (
            "joiners chained through marks join nothing after the first",
            "pay\u{034F}\u{200D}\u{034F}\u{200C}\u{034F}\u{200D}",
            &[
                (10, 13, HiddenKind::ZeroWidth),
                (15, 18, HiddenKind::ZeroWidth),
            ],
        ),
        (
            "direction marks are not hidden",
            "\u{200E}\u{200F}\u{061C}",
            &[],
        ),
        (
            "a comment runs through its close",
            "a<!-- x -->b",
            &[(1, 11, HiddenKind::HtmlComment)],
        ),
        (
            "an empty comment closes",
            "<!---->",
            &[(0, 7, HiddenKind::HtmlComment)],
        ),
        (
            "an unclosed comment runs to the text's end",
            "x <!-- open",
            &[(2, 11, HiddenKind::HtmlComment)],
        ),
        ("an incomplete opener opens nothing", "a <!- b", &[]),
        (
            "a > right after the opener ends the comment",
            "a<!-->b",
            &[(1, 6, HiddenKind::HtmlComment)],
        ),
        (
            "a -> right after the opener ends the comment",
            "<!--->b",
            &[(0, 6, HiddenKind::HtmlComment)],
        ),
        (
            "--!> closes a comment",
            "<!-- x --!> y",
            &[(0, 11, HiddenKind::HtmlComment)],
        ),
        (
            "a close whose dashes overlap an earlier dash still closes",
            "<!-- a --->b",
            &[(0, 11, HiddenKind::HtmlComment)],
        ),
        (
            "a zero-width space inside a comment is its own run too",
            "<!--\u{200B}-->",
            &[
                (0, 10, HiddenKind::HtmlComment),
                (4, 7, HiddenKind::ZeroWidth),
            ],
        ),
        (
            "runs of different kinds stay apart",
            "\u{202E}\u{200B}",
            &[
                (0, 3, HiddenKind::BidiControl),
                (3, 6, HiddenKind::ZeroWidth),
            ],
        ),
        (
            "comments apart from each other stay apart",
            "<!---->x<!---->",
            &[
                (0, 7, HiddenKind::HtmlComment),
                (8, 15, HiddenKind::HtmlComment),
            ],
        ),
    ];

    #[test]
    fn character_runs_marks_bidi_zero_width_and_html_comment_runs() {
        for (case, text, expected) in CASES {
            let runs: Vec<_> = character_runs(text)
                .into_iter()
                .map(|run| (run.start, run.end, run.kind))
                .collect();
            assert_eq!(runs, expected, "{case}");
        }
    }
}
