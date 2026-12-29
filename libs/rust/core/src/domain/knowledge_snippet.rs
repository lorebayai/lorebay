use std::iter::once;
use std::ops::Range;

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::fold_letters;

/// The passage of `content` around `word`, already folded, with `…` where text is left out.
pub(super) fn matching_snippet(content: &str, word: &str, characters: usize) -> Option<String> {
    matching_snippet_by(content, characters, |folded| {
        folded.find(word).map(|at| (true, at..at + word.len()))
    })
}

/// The passage of `content` around the best span `find_match` picks, preferring the first exact
/// match (`true`) over any earlier partial match (`false`).
pub(super) fn matching_snippet_by(
    content: &str,
    characters: usize,
    find_match: impl Fn(&str) -> Option<(bool, Range<usize>)>,
) -> Option<String> {
    let mut fallback = None;
    let mut chosen = None;
    for line in content.lines() {
        let folded = fold_letters(line);
        let Some((exact, _)) = find_match(&folded) else {
            continue;
        };
        if exact {
            chosen = Some(line);
            break;
        }
        fallback.get_or_insert(line);
    }
    let line = chosen.or(fallback)?;
    let (folded, pieces) = fold_with_pieces(line);
    let (_, span) = find_match(&folded)?;
    if span.start >= span.end {
        return None;
    }
    let first = pieces.iter().rfind(|(start, _)| *start <= span.start)?;
    let last = pieces.iter().rfind(|(start, _)| *start < span.end)?;
    let span = first.1.start..last.1.end;
    let before = line[..span.start].chars().count();
    let length = line[span].chars().count();
    // A long match leaves less room, or none, for the words before it.
    let lead = (characters / 4).min(characters.saturating_sub(length));
    let from = before.saturating_sub(lead);
    let taken: String = line.chars().skip(from).take(characters).collect();
    let start = if from > 0 { "…" } else { "" };
    let cut = line.chars().nth(from + characters).is_some();
    let end = if cut { "…" } else { "" };
    Some(format!("{start}{}{end}", taken.trim()))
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

    use super::{matching_snippet, matching_snippet_by};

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
        assert_eq!(matching_snippet("Nothing here", "refund", 40), None);
        let exact = matching_snippet_by("Card payments\nKeep cards secure", 40, |folded| {
            folded
                .find("cards")
                .map(|at| (true, at..at + 5))
                .or_else(|| folded.find("card").map(|at| (false, at..at + 4)))
        });
        assert_eq!(exact.as_deref(), Some("Keep cards secure"));
    }
}
