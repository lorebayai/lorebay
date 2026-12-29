use std::ops::Range;

use unicode_normalization::char::is_combining_mark;
use uuid::Uuid;

use crate::fold_letters;

// Shared-start matching requires at least this many shared leading chars across servers.
const SHARED_START_MIN_CHARS: usize = 4;
// At most this many trailing chars may differ on either word in a shared-start match.
const SHARED_START_MAX_DIFF_CHARS: usize = 3;
// Word-count field width in the packed sort key (handles up to 1,048,575 distinct words).
const SCORE_SHIFT: u32 = 20;
const SCORE_FIELD_MAX: i64 = (1 << SCORE_SHIFT) - 1;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum MatchKind {
    Form,
    Plain,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct SearchHit {
    pub sort_key: i64,
    pub id: Uuid,
}

pub(super) struct SearchTerm {
    chars: usize,
    cjk: bool,
    needle: String,
    shared_start: bool,
    word: String,
}

impl SearchTerm {
    fn new(word: String) -> Self {
        let chars = word.chars().count();
        let cjk = contains_cjk(&word);
        let shared_start =
            !cjk && chars >= SHARED_START_MIN_CHARS && word.chars().any(char::is_alphabetic);
        let needle = if shared_start {
            let prefix = chars
                .saturating_sub(SHARED_START_MAX_DIFF_CHARS)
                .max(SHARED_START_MIN_CHARS);
            word.chars().take(prefix).collect()
        } else {
            word.clone()
        };
        Self {
            chars,
            cjk,
            needle,
            shared_start,
            word,
        }
    }

    pub(super) fn find_span(&self, haystack: &str) -> Option<Range<usize>> {
        self.find_match(haystack).map(|(_, span)| span)
    }

    fn best_in(&self, haystack: &str) -> Option<MatchKind> {
        self.find_match(haystack).map(|(kind, _)| kind)
    }

    fn find_match(&self, haystack: &str) -> Option<(MatchKind, Range<usize>)> {
        let step = self.needle.chars().next()?.len_utf8();
        let mut first_form = None;
        let mut offset = 0;
        while let Some(relative) = haystack[offset..].find(&self.needle) {
            let at = offset + relative;
            offset = at + step;
            let Some((kind, end)) = self.check_at(haystack, at) else {
                continue;
            };
            if kind == MatchKind::Plain {
                return Some((MatchKind::Plain, at..end));
            }
            first_form.get_or_insert((kind, at..end));
        }
        first_form
    }

    fn check_at(&self, haystack: &str, at: usize) -> Option<(MatchKind, usize)> {
        if self.cjk {
            return Some((MatchKind::Plain, at + self.word.len()));
        }
        if !is_boundary(haystack[..at].chars().rev()) {
            return None;
        }
        if !self.shared_start {
            let end = at + self.word.len();
            return is_boundary(haystack[end..].chars()).then_some((MatchKind::Plain, end));
        }
        let end = next_word_end(haystack, at);
        let candidate = &haystack[at..end];
        if candidate == self.word {
            return Some((MatchKind::Plain, end));
        }
        let (lcp, cand_chars) = shared_prefix_and_len(&self.word, candidate);
        let ok = lcp >= SHARED_START_MIN_CHARS
            && self.chars.saturating_sub(lcp) <= SHARED_START_MAX_DIFF_CHARS
            && cand_chars.saturating_sub(lcp) <= SHARED_START_MAX_DIFF_CHARS;
        ok.then_some((MatchKind::Form, end))
    }
}

pub(super) struct KnowledgeSearch {
    terms: Vec<SearchTerm>,
}

impl KnowledgeSearch {
    pub(super) fn new(keyword: &str) -> Self {
        let terms = split_search_words(keyword)
            .into_iter()
            .map(SearchTerm::new)
            .collect();
        Self { terms }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// Returns a lower-is-better packed sort key, or `None` when no typed word matches.
    pub(super) fn score(
        &self,
        name_folded: &str,
        text_folded: &str,
        summary_newlines: usize,
    ) -> Option<i64> {
        let (summary_folded, body_folded) = split_summary(text_folded, summary_newlines);
        let (mut matched, mut near, mut plain) = (0_usize, 0_usize, 0_usize);
        for term in &self.terms {
            let near_hit = term.best_in(name_folded).max(term.best_in(summary_folded));
            let body_hit = if near_hit == Some(MatchKind::Plain) {
                None
            } else {
                term.best_in(body_folded)
            };
            let Some(kind) = near_hit.max(body_hit) else {
                continue;
            };
            matched += 1;
            near += usize::from(near_hit.is_some());
            plain += usize::from(kind == MatchKind::Plain);
        }
        (matched > 0).then(|| pack_sort_key(matched, near, plain))
    }

    /// Picks the best matched word found only in the body, for snippet display.
    pub(super) fn snippet_term(
        &self,
        name_folded: &str,
        summary_folded: &str,
        body_folded: &str,
    ) -> Option<&SearchTerm> {
        self.terms
            .iter()
            .filter(|term| {
                term.best_in(name_folded).is_none() && term.best_in(summary_folded).is_none()
            })
            .filter_map(|term| Some(((term.best_in(body_folded)?, term.chars), term)))
            .max_by_key(|(rank, _)| *rank)
            .map(|(_, term)| term)
    }
}

fn pack_sort_key(matched: usize, near: usize, plain: usize) -> i64 {
    let m = (matched as i64).min(SCORE_FIELD_MAX);
    let n = (near as i64).min(SCORE_FIELD_MAX);
    let p = (plain as i64).min(SCORE_FIELD_MAX);
    -((m << (SCORE_SHIFT * 2)) | (n << SCORE_SHIFT) | p)
}

/// Splits `text_folded` into `(summary_folded, body_folded)` using the raw summary's line count.
fn split_summary(text_folded: &str, summary_newlines: usize) -> (&str, &str) {
    let mut seen = 0;
    for (index, byte) in text_folded.bytes().enumerate() {
        if byte == b'\n' {
            if seen == summary_newlines {
                return (&text_folded[..index], &text_folded[index + 1..]);
            }
            seen += 1;
        }
    }
    (text_folded, "")
}

fn split_search_words(keyword: &str) -> Vec<String> {
    let folded = fold_letters(keyword);
    let mut words = Vec::new();
    let mut index = 0;
    while let Some(ch) = folded[index..].chars().next() {
        if !is_word_char(ch) {
            index += ch.len_utf8();
            continue;
        }
        let end = next_word_end(&folded, index);
        let word = &folded[index..end];
        if !words.iter().any(|seen: &String| seen == word) {
            words.push(word.to_owned());
        }
        index = end;
    }
    words
}

fn next_word_end(text: &str, start: usize) -> usize {
    let mut end = 0;
    let mut chars = text[start..].char_indices().peekable();
    while let Some((rel, ch)) = chars.next() {
        if is_word_char(ch) {
            end = rel + ch.len_utf8();
        } else if is_apostrophe(ch) && chars.peek().is_some_and(|&(_, next)| is_word_char(next)) {
            continue;
        } else {
            break;
        }
    }
    start + end
}

fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || is_combining_mark(character)
}

fn is_apostrophe(character: char) -> bool {
    matches!(character, '\'' | '\u{2019}')
}

fn is_boundary(mut chars: impl Iterator<Item = char>) -> bool {
    match chars.next() {
        None => true,
        Some(ch) if is_word_char(ch) => false,
        Some(ch) if is_apostrophe(ch) => chars.next().is_none_or(|next| !is_word_char(next)),
        Some(_) => true,
    }
}

fn shared_prefix_and_len(left: &str, right: &str) -> (usize, usize) {
    let (mut l_chars, mut r_chars) = (left.chars(), right.chars());
    let (mut lcp, mut right_len) = (0, 0);
    loop {
        match (l_chars.next(), r_chars.next()) {
            (Some(a), Some(b)) if a == b => {
                lcp += 1;
                right_len += 1;
            }
            (_, Some(_)) => {
                right_len += 1 + r_chars.count();
                break;
            }
            _ => break,
        }
    }
    (lcp, right_len)
}

fn contains_cjk(word: &str) -> bool {
    word.chars().any(|ch| {
        matches!(
            ch,
            '\u{1100}'..='\u{11FF}'
                | '\u{3005}'
                | '\u{3040}'..='\u{312F}'
                | '\u{3130}'..='\u{318F}'
                | '\u{31A0}'..='\u{31FF}'
                | '\u{3400}'..='\u{4DBF}'
                | '\u{4E00}'..='\u{9FFF}'
                | '\u{A960}'..='\u{A97F}'
                | '\u{AC00}'..='\u{D7FF}'
                | '\u{F900}'..='\u{FAFF}'
                | '\u{20000}'..='\u{3FFFF}'
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{KnowledgeSearch, MatchKind, split_search_words, split_summary};

    #[test]
    fn knowledge_search_splits_words_and_summaries() {
        assert_eq!(
            split_search_words("When is the doctor's / doctor\u{2019}s 'quoted' dogs' fridge?"),
            [
                "when",
                "is",
                "the",
                "doctor's",
                "doctor\u{2019}s",
                "quoted",
                "dogs",
                "fridge"
            ]
        );
        assert_eq!(
            split_search_words("% _ \\ ??? \u{200B}"),
            Vec::<String>::new()
        );
        assert_eq!(split_search_words("a%_b\\"), ["a", "b"]);
        assert_eq!(split_search_words("a a"), ["a"]);
        assert_eq!(
            split_summary("notes\nfridge\nbody line", 1),
            ("notes\nfridge", "body line")
        );
    }

    #[test]
    fn knowledge_search_matches_by_word_rules() {
        for (query, text, expected) in [
            ("a", "a cat", Some(MatchKind::Plain)),
            ("a", "cat", None),
            ("is", "this", None),
            ("the", "other", None),
            ("cat", "cats", None),
            ("cats", "cat", None),
            ("card", "discard", None),
            ("cards", "company card", Some(MatchKind::Form)),
            ("card", "company cards", Some(MatchKind::Form)),
            ("clearing", "cleared", Some(MatchKind::Form)),
            ("cleared", "clearing", Some(MatchKind::Form)),
            ("clearing", "unclear", None),
            ("cleared", "nuclear", None),
            ("clear", "clearheaded", None),
            ("limits", "limit", Some(MatchKind::Form)),
            ("limits", "preliminary", None),
            ("policy", "policies", Some(MatchKind::Form)),
            ("policies", "policy", Some(MatchKind::Form)),
            ("10000", "10001", None),
            ("doctor's", "doctor", Some(MatchKind::Form)),
            ("abababac", "ababababac", Some(MatchKind::Form)),
            ("abababac", "abab abababac", Some(MatchKind::Plain)),
            (
                "\u{6771}\u{4EAC}",
                "\u{524D}\u{6771}\u{4EAC}\u{5F8C}",
                Some(MatchKind::Plain),
            ),
        ] {
            let search = KnowledgeSearch::new(query);
            assert_eq!(search.terms[0].best_in(text), expected, "{query} in {text}");
        }

        let card = KnowledgeSearch::new("card");
        assert_eq!(card.terms[0].find_span("discard a card here"), Some(10..14));
        let limits = KnowledgeSearch::new("limits");
        assert_eq!(
            limits.terms[0].find_span("preliminary limit and limits"),
            Some(22..28)
        );
        assert_eq!(limits.terms[0].find_span("preliminary limit"), Some(12..17));

        let multi = KnowledgeSearch::new("when is the fridge cleared");
        let fridge = multi.score("a", "notes\nthe fridge is cleared", 0).unwrap();
        let filler = multi.score("b", "when is the\nbody", 0).unwrap();
        assert!(fridge < filler);
    }
}
