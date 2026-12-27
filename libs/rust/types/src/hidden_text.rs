use std::ops::{Range, RangeInclusive};

use serde::{Deserialize, Serialize};
use typed_builder::TypedBuilder;
use unicode_general_category::{GeneralCategory, get_general_category};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HiddenTextKind {
    BidiControl,
    ZeroWidth,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TextHiddenKind {
    BackgroundColor,
    BidiControl,
    HiddenStyle,
    HtmlComment,
    OffPage,
    TinyFont,
    ZeroWidth,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub struct TextHiddenRun {
    pub start: u64,
    pub end: u64,
    pub kind: TextHiddenKind,
}

/// UTF-8 byte ranges of hidden characters; direction marks and joiners within words or emoji stay intact.
pub fn hidden_chars(text: &str) -> impl Iterator<Item = (Range<usize>, HiddenTextKind)> + '_ {
    // Each candidate is three UTF-8 bytes; scanning their encodings skips decoding ordinary text.
    text.as_bytes()
        .windows(HIDDEN_CHAR_BYTES)
        .enumerate()
        .filter_map(move |(start, bytes)| {
            let kind = match bytes {
                [0xE2, 0x80, 0xAA..=0xAE] | [0xE2, 0x81, 0xA6..=0xA9] => {
                    HiddenTextKind::BidiControl
                }
                [0xE2, 0x80, 0x8B] | [0xE2, 0x81, 0xA0] => HiddenTextKind::ZeroWidth,
                [0xEF, 0xBB, 0xBF] if start > 0 => HiddenTextKind::ZeroWidth,
                [0xE2, 0x80, 0x8C..=0x8D] if !joins(text, start) => HiddenTextKind::ZeroWidth,
                _ => return None,
            };
            Some((start..start + HIDDEN_CHAR_BYTES, kind))
        })
}

/// Whether the character controls text or prints as a blank; `hidden_chars` judges the two joiners.
pub fn is_unseen(character: char) -> bool {
    let unseen = matches!(
        get_general_category(character),
        GeneralCategory::Control
            | GeneralCategory::Format
            | GeneralCategory::LineSeparator
            | GeneralCategory::ParagraphSeparator
    );
    BLANKS.contains(&character) || (unseen && !matches!(character, '\u{200c}' | '\u{200d}'))
}

/// Whether the character draws something of its own.
pub fn is_visible(character: char) -> bool {
    !character.is_whitespace()
        && !BLANKS.contains(&character)
        && !matches!(
            get_general_category(character),
            GeneralCategory::EnclosingMark
                | GeneralCategory::Format
                | GeneralCategory::NonspacingMark
                | GeneralCategory::PrivateUse
                | GeneralCategory::SpacingMark
                | GeneralCategory::Unassigned
        )
}

/// The characters without what shows as nothing: unseen ones, variation selectors other than one
/// that picks how a visible character is drawn, and joiners that join no letters or emoji.
pub fn shown_characters(characters: impl Iterator<Item = char>) -> String {
    let mut kept = String::new();
    let mut selectable = false;
    for character in characters.filter(|&character| !is_unseen(character)) {
        match character {
            '\u{FE0E}' | '\u{FE0F}' if selectable => kept.push(character),
            '\u{180B}'..='\u{180D}'
            | '\u{180F}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{E0100}'..='\u{E01EF}' => {}
            _ => kept.push(character),
        }
        selectable = is_visible(character);
    }
    // Judged after the removals, which can leave a joiner with nothing to join.
    let hidden: Vec<_> = hidden_chars(&kept).map(|(range, _)| range).collect();
    for range in hidden.into_iter().rev() {
        kept.replace_range(range, "");
    }
    kept
}

/// How much of `body`, the text after a `<!--`, an HTML parser reads into the comment: through its first close, or all
/// of it when unclosed.
pub fn html_comment_length(body: &str) -> usize {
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

/// The bidi controls, zero-width characters and HTML comments in `text`, as runs sorted by start, then end.
pub fn character_hidden_runs(text: &str) -> Vec<TextHiddenRun> {
    let mut runs = class_runs(text);
    runs.extend(comment_runs(text));
    runs.sort_by_key(|run| (run.start, run.end));
    runs
}

// Fillers that print as empty space but count as letters, marks or symbols.
const BLANKS: [char; 6] = [
    '\u{34f}', '\u{115f}', '\u{1160}', '\u{2800}', '\u{3164}', '\u{ffa0}',
];
// An HTML parser ends a comment at a `>` or `->` right after its `<!--`.
const COMMENT_ABRUPT_CLOSES: [&str; 2] = [">", "->"];
const COMMENT_CLOSE_END: char = '>';
const COMMENT_CLOSES: [&str; 2] = ["-->", "--!>"];
const COMMENT_OPEN: &str = "<!--";
const EMOJI: [RangeInclusive<char>; 5] = [
    '\u{1F000}'..='\u{1FAFF}',
    '\u{2194}'..='\u{2195}',
    '\u{2600}'..='\u{27BF}',
    '\u{2B1B}'..='\u{2B1B}',
    '\u{FE0F}'..='\u{FE0F}',
];
const HIDDEN_CHAR_BYTES: usize = 3;

fn byte_offset(length: usize) -> u64 {
    u64::try_from(length).unwrap_or(u64::MAX)
}

fn class_runs(text: &str) -> Vec<TextHiddenRun> {
    let mut runs = Vec::new();
    for (range, kind) in hidden_chars(text) {
        let kind = match kind {
            HiddenTextKind::BidiControl => TextHiddenKind::BidiControl,
            HiddenTextKind::ZeroWidth => TextHiddenKind::ZeroWidth,
        };
        push_merged(
            &mut runs,
            byte_offset(range.start),
            byte_offset(range.end),
            kind,
        );
    }
    runs
}

fn comment_runs(text: &str) -> Vec<TextHiddenRun> {
    let mut runs = Vec::new();
    let mut from = 0;
    while let Some(open) = text.get(from..).and_then(|rest| rest.find(COMMENT_OPEN)) {
        let start = from + open;
        let body_start = start + COMMENT_OPEN.len();
        let end = body_start + html_comment_length(text.get(body_start..).unwrap_or_default());
        push_merged(
            &mut runs,
            byte_offset(start),
            byte_offset(end),
            TextHiddenKind::HtmlComment,
        );
        from = end;
    }
    runs
}

fn push_merged(runs: &mut Vec<TextHiddenRun>, start: u64, end: u64, kind: TextHiddenKind) {
    if let Some(last) = runs.last_mut()
        && last.kind == kind
        && last.end == start
    {
        last.end = end;
        return;
    }
    runs.push(TextHiddenRun { start, end, kind });
}

fn joins(text: &str, start: usize) -> bool {
    let before = &text[..start];
    let Some(previous) = before.chars().next_back() else {
        return false;
    };
    let next = text[start + HIDDEN_CHAR_BYTES..].chars().next();
    if is_emoji(previous) && next.is_some_and(is_emoji) {
        return true;
    }
    // Only the mark run immediately before this joiner needs a base; a prior joiner ends that run.
    if is_mark(previous) {
        return before
            .chars()
            .rev()
            .find(|&c| !is_mark(c))
            .is_some_and(char::is_alphabetic);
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
