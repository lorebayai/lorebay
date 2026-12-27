use std::iter::from_fn;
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

/// UTF-8 byte ranges of hidden characters; direction marks, joiners within words or emoji,
/// England/Scotland/Wales flags and single variation selectors on valid bases stay intact.
pub fn hidden_chars(text: &str) -> impl Iterator<Item = (Range<usize>, HiddenTextKind)> + '_ {
    let bytes = text.as_bytes();
    let mut pos = 0;
    // Match candidate leading bytes so ordinary text skips decoding and category lookups.
    from_fn(move || {
        while pos < bytes.len() {
            let start = pos;
            let first = bytes[start];
            if first == 0xF0
                && let Some(len) = region_flag_len(&bytes[start..])
            {
                pos += len;
                continue;
            }
            if matches!(first, 0xC2 | 0xE1 | 0xE2 | 0xEF | 0xF0 | 0xF3)
                && let Some((len, kind)) = hidden_at(text, bytes, start)
            {
                pos += len;
                return Some((start..start + len, kind));
            }
            pos += 1;
        }
        None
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
    let comments = comment_runs(text);
    if !comments.is_empty() {
        let (stripped, pieces) = strip_byte_ranges(text, &comments);
        let mut extra = Vec::new();
        let (mut piece_idx, mut run_idx) = (0, 0);
        for (range, kind) in hidden_chars(&stripped) {
            while piece_idx + 1 < pieces.len() && pieces[piece_idx + 1].0 <= range.start {
                piece_idx += 1;
            }
            let (stripped_base, orig_base) = pieces[piece_idx];
            let start = byte_offset(orig_base + (range.start - stripped_base));
            let end = byte_offset(orig_base + (range.end - stripped_base));
            let kind = hidden_text_kind(kind);
            while run_idx < runs.len() && runs[run_idx].end <= start {
                run_idx += 1;
            }
            let covered = runs
                .get(run_idx)
                .is_some_and(|run| run.kind == kind && run.start <= start && end <= run.end);
            if !covered {
                extra.push(TextHiddenRun { start, end, kind });
            }
        }
        runs.extend(extra);
        runs.extend(comments);
    }
    runs.sort_by_key(|run| (run.start, run.end));
    runs
}

fn hidden_text_kind(kind: HiddenTextKind) -> TextHiddenKind {
    match kind {
        HiddenTextKind::BidiControl => TextHiddenKind::BidiControl,
        HiddenTextKind::ZeroWidth => TextHiddenKind::ZeroWidth,
    }
}

fn strip_byte_ranges(text: &str, runs: &[TextHiddenRun]) -> (String, Vec<(usize, usize)>) {
    let mut stripped = String::with_capacity(text.len());
    let mut pieces = Vec::with_capacity(runs.len() + 1);
    let mut cursor = 0;
    for run in runs {
        let start = usize::try_from(run.start).unwrap_or(text.len());
        let end = usize::try_from(run.end).unwrap_or(text.len());
        if start > cursor {
            pieces.push((stripped.len(), cursor));
            stripped.push_str(&text[cursor..start]);
        }
        cursor = cursor.max(end);
    }
    if cursor < text.len() {
        pieces.push((stripped.len(), cursor));
        stripped.push_str(&text[cursor..]);
    }
    (stripped, pieces)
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
// CJK unified and compatibility ideographs, including extensions A through J.
const HAN: [RangeInclusive<char>; 7] = [
    '\u{3400}'..='\u{4DBF}',
    '\u{4E00}'..='\u{9FFF}',
    '\u{F900}'..='\u{FAFF}',
    '\u{20000}'..='\u{2A6DF}',
    '\u{2A700}'..='\u{2EE5F}',
    '\u{2F800}'..='\u{2FA1F}',
    '\u{30000}'..='\u{3347F}',
];
const HIDDEN_CHAR_BYTES: usize = 3;
const REGION_FLAGS: [&str; 3] = [
    "\u{1F3F4}\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
    "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
    "\u{1F3F4}\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}",
];

fn region_flag_len(rest: &[u8]) -> Option<usize> {
    if rest.len() < REGION_FLAGS[0].len() {
        return None;
    }
    REGION_FLAGS
        .iter()
        .find(|flag| rest.starts_with(flag.as_bytes()))
        .map(|flag| flag.len())
}

fn hidden_at(text: &str, bytes: &[u8], start: usize) -> Option<(usize, HiddenTextKind)> {
    match &bytes[start..] {
        [0xC2, 0xAD, ..] => {
            (!between_letters(text, start, 2)).then_some((2, HiddenTextKind::ZeroWidth))
        }
        [first @ (0xE1 | 0xE2 | 0xEF), second, third, ..] => {
            hidden_three_byte(text, start, [*first, *second, *third])
        }
        [first @ (0xF0 | 0xF3), second, third, fourth, ..] => {
            hidden_four_byte(text, start, [*first, *second, *third, *fourth])
        }
        _ => None,
    }
}

fn hidden_three_byte(text: &str, start: usize, bytes: [u8; 3]) -> Option<(usize, HiddenTextKind)> {
    let kind = match bytes {
        [0xE2, 0x80, 0xAA..=0xAE] | [0xE2, 0x81, 0xA6..=0xA9] => HiddenTextKind::BidiControl,
        [0xE1, 0xA0, 0x8E]
        | [0xE2, 0x80, 0x8B]
        | [0xE2, 0x81, 0xA0..=0xA4]
        | [0xE2, 0x81, 0xAA..=0xAF]
        | [0xEF, 0xBF, 0xB9..=0xBB] => HiddenTextKind::ZeroWidth,
        [0xEF, 0xBB, 0xBF] if start > 0 => HiddenTextKind::ZeroWidth,
        [0xE2, 0x80, 0x8C..=0x8D] if !joins(text, start) => HiddenTextKind::ZeroWidth,
        [0xEF, 0xB8, 0x80..=0x8F] if !takes_symbol_selector(text, start) => {
            HiddenTextKind::ZeroWidth
        }
        _ => return None,
    };
    Some((HIDDEN_CHAR_BYTES, kind))
}

fn hidden_four_byte(text: &str, start: usize, bytes: [u8; 4]) -> Option<(usize, HiddenTextKind)> {
    let hidden = match bytes {
        [0xF0, 0x93, 0x90, 0xB0..=0xBF]
        | [0xF0, 0x9B, 0xB2, 0xA0..=0xA3]
        | [0xF0, 0x9D, 0x85, 0xB3..=0xBA]
        | [0xF3, 0xA0, 0x80..=0x81, 0x80..=0xBF] => true,
        [0xF3, 0xA0, 0x84..=0x86, _] | [0xF3, 0xA0, 0x87, 0x80..=0xAF] => {
            !takes_han_selector(text, start)
        }
        [0xF3, 0xA0..=0xAF, _, _] => text[start..]
            .chars()
            .next()
            .is_some_and(|ch| get_general_category(ch) == GeneralCategory::Unassigned),
        _ => false,
    };
    hidden.then_some((4, HiddenTextKind::ZeroWidth))
}

fn between_letters(text: &str, start: usize, len: usize) -> bool {
    text[..start]
        .chars()
        .next_back()
        .is_some_and(char::is_alphabetic)
        && text[start + len..]
            .chars()
            .next()
            .is_some_and(char::is_alphabetic)
}

fn takes_symbol_selector(text: &str, start: usize) -> bool {
    let Some(previous) = text[..start].chars().next_back() else {
        return false;
    };
    if previous == '\u{FE0F}' {
        return false;
    }
    if is_han(previous) && matches!(text[start..].chars().next(), Some('\u{FE00}'..='\u{FE02}')) {
        return true;
    }
    if is_emoji(previous)
        || is_symbol(previous)
        || matches!(previous, '\u{203C}' | '\u{2049}' | '\u{2139}' | '\u{3030}')
    {
        return true;
    }
    matches!(previous, '0'..='9' | '#' | '*')
        && text[start..].starts_with('\u{FE0F}')
        && text[start + HIDDEN_CHAR_BYTES..].starts_with('\u{20E3}')
}

fn takes_han_selector(text: &str, start: usize) -> bool {
    text[..start].chars().next_back().is_some_and(is_han)
}

fn is_han(character: char) -> bool {
    HAN.iter().any(|range| range.contains(&character))
}

fn is_symbol(character: char) -> bool {
    matches!(
        get_general_category(character),
        GeneralCategory::CurrencySymbol
            | GeneralCategory::MathSymbol
            | GeneralCategory::ModifierSymbol
            | GeneralCategory::OtherSymbol
    )
}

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
    if previous == '\u{FE0F}' && !takes_symbol_selector(text, start - HIDDEN_CHAR_BYTES) {
        return false;
    }
    let next = text[start + HIDDEN_CHAR_BYTES..].chars().next();
    if is_emoji(previous) && next.is_some_and(|ch| ch != '\u{FE0F}' && is_emoji(ch)) {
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
