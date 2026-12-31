use std::iter::once;
use std::ops::Range;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::text_length::grapheme_ends;
use crate::{fold_letters, grapheme_prefix};

/// The passage of `content` around `word`, already folded, with `…` where text is left out.
pub(super) fn matching_snippet(content: &str, word: &str, characters: usize) -> Option<String> {
    if word.is_ascii() && !word.is_empty() {
        let target = word.as_bytes();
        let line = content.lines().find(|line| {
            if line.is_ascii() {
                ascii_find_folded(line.as_bytes(), target).is_some()
            } else {
                fold_letters(line).contains(word)
            }
        })?;
        if line.is_ascii() {
            let start = ascii_find_folded(line.as_bytes(), target)?;
            return Some(format_snippet(line, start..start + word.len(), characters));
        }
        return snippet_on_line(line, characters, |folded| {
            folded.find(word).map(|at| at..at + word.len())
        });
    }
    matching_snippet_by(content, characters, |folded| {
        folded.find(word).map(|at| at..at + word.len())
    })
}

/// The passage of `content` around the first span `find_match` picks.
pub(super) fn matching_snippet_by(
    content: &str,
    characters: usize,
    find_match: impl Fn(&str) -> Option<Range<usize>>,
) -> Option<String> {
    let line = content.lines().find(|line| {
        let folded = fold_letters(line);
        find_match(&folded).is_some()
    })?;
    snippet_on_line(line, characters, find_match)
}

fn snippet_on_line(
    line: &str,
    characters: usize,
    find_match: impl Fn(&str) -> Option<Range<usize>>,
) -> Option<String> {
    let (folded, pieces) = fold_with_pieces(line);
    let span = find_match(&folded)?;
    if span.start >= span.end {
        return None;
    }
    let first = pieces.iter().rfind(|(start, _)| *start <= span.start)?;
    let last = pieces.iter().rfind(|(start, _)| *start < span.end)?;
    Some(format_snippet(line, first.1.start..last.1.end, characters))
}

fn format_snippet(line: &str, span: Range<usize>, characters: usize) -> String {
    let before = line[..span.start].chars().count();
    let length = line[span].chars().count();
    // A long match leaves less room, or none, for the words before it.
    let lead = (characters / 4).min(characters.saturating_sub(length));
    let from = before.saturating_sub(lead);
    let search_start = line
        .char_indices()
        .nth(from)
        .map_or(line.len(), |(index, _)| index);
    let start_byte = if search_start == 0 {
        0
    } else {
        grapheme_ends(line)
            .take_while(|&end| end <= search_start)
            .last()
            .unwrap_or(0)
    };
    let rest = &line[start_byte..];
    let taken = grapheme_prefix(rest, characters);
    let start = if start_byte > 0 { "…" } else { "" };
    let end = if taken.len() < rest.len() { "…" } else { "" };
    format!("{start}{}{end}", taken.trim())
}

fn ascii_find_folded(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle))
}

/// Folds `line` alongside the byte spans in `line` that each folded piece came from.
fn fold_with_pieces(line: &str) -> (String, Vec<(usize, Range<usize>)>) {
    let ends = line
        .char_indices()
        .skip(1)
        .filter(|&(_, character)| !joins_previous(character))
        .map(|(index, _)| index)
        .chain(once(line.len()));
    let mut folded = String::new();
    let mut pieces = Vec::new();
    let mut from = 0;
    for to in ends {
        pieces.push((folded.len(), from..to));
        folded.push_str(&fold_letters(&line[from..to]));
        from = to;
    }
    (folded, pieces)
}

// A mark, or a Hangul vowel or final, composes with what precedes it, so the two fold together.
fn joins_previous(character: char) -> bool {
    once(character).nfkd().next().is_some_and(|first| {
        is_combining_mark(first)
            || matches!(first, '\u{1160}'..='\u{11FF}' | '\u{D7B0}'..='\u{D7FF}')
    })
}

#[cfg(test)]
mod tests {
    use crate::fold_letters;

    use super::matching_snippet;

    #[test]
    fn matching_snippet_keeps_the_match_in_the_passage() {
        let sharp = format!("{}{}", "x".repeat(100), "\u{DF}".repeat(40));
        let halfwidth = format!("{} \u{FF76}\u{FF9E}\u{FF7D} tail", "x".repeat(60));
        for (content, typed, expected) in [
            (
                "Refunds are paid within five days of a request.",
                "refunds".to_owned(),
                "Refunds are paid within five days of a r\u{2026}".to_owned(),
            ),
            (
                "Title\nAsk the finance team before any refund",
                "refund".to_owned(),
                "\u{2026}efore any refund".to_owned(),
            ),
            (
                &sharp,
                "s".repeat(80),
                format!("\u{2026}{}", "\u{DF}".repeat(40)),
            ),
            (
                &halfwidth,
                "\u{30AC}\u{30B9}".to_owned(),
                format!("\u{2026}{} \u{FF76}\u{FF9E}\u{FF7D} tail", "x".repeat(9)),
            ),
        ] {
            let snippet = matching_snippet(content, &fold_letters(&typed), 40);
            assert_eq!(snippet, Some(expected), "{typed}");
        }
        assert_eq!(
            matching_snippet("开始 望\u{E0100} 后续", "开始", 4).as_deref(),
            Some("开始…"),
        );
        assert_eq!(matching_snippet("Nothing here", "refund", 40), None);
    }
}
