use std::ops::RangeInclusive;

use unicode_general_category::{GeneralCategory, get_general_category};

use crate::cut::count;
use crate::{ExtractedRun, HiddenKind};

/// The bidi controls, zero-width characters and HTML comments in `text`, as runs sorted by start, then end.
pub(crate) fn character_runs(text: &str) -> Vec<ExtractedRun> {
    let mut runs = class_runs(text);
    runs.extend(comment_runs(text));
    runs.sort_by_key(|run| (run.start, run.end));
    runs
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

const BIDI_CONTROLS: [RangeInclusive<char>; 2] = ['\u{202A}'..='\u{202E}', '\u{2066}'..='\u{2069}'];
const BOM: char = '\u{FEFF}';
// An HTML parser ends a comment at a `>` or `->` right after its `<!--`.
const COMMENT_ABRUPT_CLOSES: [&str; 2] = [">", "->"];
const COMMENT_CLOSE_END: char = '>';
const COMMENT_CLOSES: [&str; 2] = ["-->", "--!>"];
const COMMENT_OPEN: &str = "<!--";
const EMOJI: [RangeInclusive<char>; 3] = [
    '\u{1F000}'..='\u{1FAFF}',
    '\u{2600}'..='\u{27BF}',
    '\u{FE0F}'..='\u{FE0F}',
];
const JOINERS: [char; 2] = ['\u{200C}', '\u{200D}'];
const ZERO_WIDTH: [char; 2] = ['\u{200B}', '\u{2060}'];

fn class_runs(text: &str) -> Vec<ExtractedRun> {
    let mut runs = Vec::new();
    let (mut previous, mut base) = (None, None);
    let mut characters = text.char_indices().peekable();
    while let Some((start, character)) = characters.next() {
        let next = characters.peek().map(|&(_, next)| next);
        if let Some(kind) = class_kind(previous, base, character, next) {
            let end = start + character.len_utf8();
            push_merged(&mut runs, count(start), count(end), kind);
        }
        previous = Some(character);
        if JOINERS.contains(&character) {
            base = None;
        } else if !is_mark(character) {
            base = Some(character);
        }
    }
    runs
}

fn class_kind(
    previous: Option<char>,
    base: Option<char>,
    character: char,
    next: Option<char>,
) -> Option<HiddenKind> {
    if BIDI_CONTROLS.iter().any(|range| range.contains(&character)) {
        Some(HiddenKind::BidiControl)
    } else if ZERO_WIDTH.contains(&character) {
        Some(HiddenKind::ZeroWidth)
    } else if character == BOM {
        // A byte order mark that starts the text gives its encoding and hides nothing; only one inside can.
        previous.map(|_| HiddenKind::ZeroWidth)
    } else if JOINERS.contains(&character) && !joins(previous, base, next) {
        Some(HiddenKind::ZeroWidth)
    } else {
        None
    }
}

/// Whether a joiner between `previous` and `next` sits inside a word or an emoji sequence, where it shapes the text;
/// `base` is the last character before it that is not a combining mark, None when a joiner came after that one.
fn joins(previous: Option<char>, base: Option<char>, next: Option<char>) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    if is_emoji(previous) && next.is_some_and(is_emoji) {
        return true;
    }
    // Indic scripts join after a virama, a combining mark on a letter: a half form inside a word, or a chillu that
    // ends one.
    if is_mark(previous) {
        return base.is_some_and(char::is_alphabetic);
    }
    previous.is_alphabetic() && next.is_some_and(is_word)
}

fn is_emoji(character: char) -> bool {
    EMOJI.iter().any(|range| range.contains(&character))
}

fn is_mark(character: char) -> bool {
    matches!(
        get_general_category(character),
        GeneralCategory::EnclosingMark
            | GeneralCategory::NonspacingMark
            | GeneralCategory::SpacingMark
    )
}

fn is_word(character: char) -> bool {
    character.is_alphabetic() || is_mark(character)
}

fn comment_runs(text: &str) -> Vec<ExtractedRun> {
    let mut runs = Vec::new();
    let mut from = 0;
    while let Some(open) = text.get(from..).and_then(|rest| rest.find(COMMENT_OPEN)) {
        let start = from + open;
        let body_start = start + COMMENT_OPEN.len();
        let end = body_start + comment_length(text.get(body_start..).unwrap_or_default());
        push_merged(&mut runs, count(start), count(end), HiddenKind::HtmlComment);
        from = end;
    }
    runs
}

/// How much of `body`, the text after a `<!--`, an HTML parser reads into the comment: through its first close, or all
/// of it when unclosed.
fn comment_length(body: &str) -> usize {
    if let Some(close) = COMMENT_ABRUPT_CLOSES
        .iter()
        .find(|close| body.starts_with(**close))
    {
        return close.len();
    }
    // Checking each `>` once for a close before it, rather than searching for every close, reads the text in one pass.
    body.match_indices(COMMENT_CLOSE_END)
        .map(|(at, close_end)| at + close_end.len())
        .find(|&end| {
            body.get(..end)
                .is_some_and(|head| COMMENT_CLOSES.iter().any(|close| head.ends_with(close)))
        })
        .unwrap_or(body.len())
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

    const CASES: [Case; 37] = [
        ("plain text hides nothing", "plain", &[]),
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
            "a joiner before a presentation selector stays in the emoji sequence",
            "\u{1F468}\u{200D}\u{FE0F}",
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
