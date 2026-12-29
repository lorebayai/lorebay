use std::ops::Range;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use unicode_normalization::char::is_combining_mark;
use uuid::Uuid;

use crate::fold_letters;

// Servers must agree on these thresholds so pagination scores match across a fleet.
const WHOLE_WORD_MAX_CHARS: usize = 2;
const SHARED_START_MIN_CHARS: usize = 4;
const SHARED_START_MAX_DIFF_CHARS: usize = 3;
// Word-count field width in the packed sort key (up to 65,535 distinct words per field).
const SCORE_SHIFT: u32 = 16;
const SCORE_FIELD_MAX: i64 = (1 << SCORE_SHIFT) - 1;
// Bounds decoded cursor memory so a forged cursor cannot allocate unbounded space.
const BITSET_MAX_SPAN: i64 = 65_536;
const MAX_REMAINING_NUMBERS: usize = 100_000;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum MatchKind {
    Form,
    Plain,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct SearchHit {
    pub sort_key: i64,
    pub id: Uuid,
    pub number: i64,
}

/// Encodes a non-empty set of positive entry numbers, picking range list or bitset by length.
pub(super) fn encode_number_set(numbers: &mut [i64]) -> String {
    numbers.sort_unstable();
    let ranges = encode_ranges(numbers);
    let (Some(&min), Some(&max)) = (numbers.first(), numbers.last()) else {
        return String::new();
    };
    let span = max.saturating_sub(min);
    if min < 1 || span > BITSET_MAX_SPAN {
        return ranges;
    }
    let mut bits = vec![0_u8; (span as usize / 8) + 1];
    for &number in numbers.iter() {
        let offset = (number - min) as usize;
        bits[offset / 8] |= 1_u8 << (offset % 8);
    }
    let bitset = format!("b:{min}:{}", URL_SAFE_NO_PAD.encode(bits));
    if bitset.len() < ranges.len() {
        bitset
    } else {
        ranges
    }
}

/// Decodes a cursor's remaining entry numbers, rejecting malformed or oversized payloads.
pub(super) fn decode_number_set(raw: &str) -> Option<Vec<i64>> {
    let numbers = if let Some(rest) = raw.strip_prefix("b:") {
        decode_bitset(rest)?
    } else {
        decode_ranges(raw)?
    };
    (!numbers.is_empty() && numbers.len() <= MAX_REMAINING_NUMBERS).then_some(numbers)
}

fn encode_ranges(sorted: &[i64]) -> String {
    let mut out = String::new();
    let mut index = 0;
    while index < sorted.len() {
        let start = sorted[index];
        let mut end = start;
        while index + 1 < sorted.len() && sorted[index + 1] <= end.saturating_add(1) {
            index += 1;
            end = sorted[index];
        }
        if !out.is_empty() {
            out.push(',');
        }
        if start == end {
            out.push_str(&start.to_string());
        } else {
            out.push_str(&format!("{start}-{end}"));
        }
        index += 1;
    }
    out
}

fn decode_ranges(raw: &str) -> Option<Vec<i64>> {
    let mut out = Vec::new();
    for part in raw.split(',') {
        let (start, end) = match part.split_once('-') {
            Some((a, b)) => (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?),
            None => {
                let single = part.parse::<i64>().ok()?;
                (single, single)
            }
        };
        if start < 1 || end < start {
            return None;
        }
        let count = usize::try_from(end.checked_sub(start)?.checked_add(1)?).ok()?;
        if out.len().saturating_add(count) > MAX_REMAINING_NUMBERS {
            return None;
        }
        out.extend(start..=end);
    }
    Some(out)
}

fn decode_bitset(raw: &str) -> Option<Vec<i64>> {
    let (min_raw, bits_raw) = raw.split_once(':')?;
    let min = min_raw.parse::<i64>().ok()?;
    let bytes = URL_SAFE_NO_PAD.decode(bits_raw).ok()?;
    let max_bytes = (BITSET_MAX_SPAN as usize / 8) + 1;
    if min < 1 || bytes.is_empty() || bytes.len() > max_bytes {
        return None;
    }
    let mut out = Vec::new();
    for (byte_index, byte) in bytes.into_iter().enumerate() {
        for bit in 0..8_u8 {
            if (byte & (1_u8 << bit)) != 0 {
                let offset = i64::try_from(byte_index * 8 + usize::from(bit)).ok()?;
                if offset > BITSET_MAX_SPAN {
                    return None;
                }
                out.push(min.checked_add(offset)?);
            }
        }
    }
    Some(out)
}

pub(super) struct SearchTerm {
    chars: usize,
    cjk: bool,
    needle: String,
    shared_start: bool,
    whole_word: bool,
    word: String,
}

impl SearchTerm {
    fn new(word: String) -> Self {
        let chars = word.chars().count();
        let cjk = contains_cjk(&word);
        let has_alpha = word.chars().any(char::is_alphabetic);
        let whole_word = !cjk && has_alpha && chars <= WHOLE_WORD_MAX_CHARS;
        let shared_start = !cjk && has_alpha && chars >= SHARED_START_MIN_CHARS;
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
            whole_word,
            word,
        }
    }

    pub(super) fn find_snippet_match(&self, haystack: &str) -> Option<(bool, Range<usize>)> {
        self.find_match(haystack)
            .map(|(kind, span)| (kind == MatchKind::Plain, span))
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
        if self.cjk || (!self.whole_word && !self.shared_start) {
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
        let all_plain = plain == self.terms.len();
        (matched > 0).then(|| pack_sort_key(all_plain, matched, near, plain))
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

fn pack_sort_key(all_plain: bool, matched: usize, near: usize, plain: usize) -> i64 {
    let exact = i64::from(all_plain);
    let m = (matched as i64).min(SCORE_FIELD_MAX);
    let n = (near as i64).min(SCORE_FIELD_MAX);
    let p = (plain as i64).min(SCORE_FIELD_MAX);
    -((exact << (SCORE_SHIFT * 3)) | (m << (SCORE_SHIFT * 2)) | (n << SCORE_SHIFT) | p)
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
                | '\u{3007}'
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
    use crate::fold_letters;

    use super::{
        KnowledgeSearch, MatchKind, decode_number_set, encode_number_set, split_search_words,
        split_summary,
    };

    #[test]
    fn knowledge_search_splits_words_and_summaries() {
        assert_eq!(
            split_search_words("When is the doctor's 'quoted' dogs' fridge?"),
            ["when", "is", "the", "doctor's", "quoted", "dogs", "fridge"]
        );
        assert_eq!(
            split_search_words("doctor\u{2019}s"),
            [fold_letters("doctor\u{2019}s")]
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
            ("the", "other", Some(MatchKind::Plain)),
            ("cat", "cats", Some(MatchKind::Plain)),
            ("cats", "cat", None),
            ("api", "api\u{4ED5}\u{69D8}", Some(MatchKind::Plain)),
            ("20", "2026", Some(MatchKind::Plain)),
            ("4", "q4", Some(MatchKind::Plain)),
            ("2026", "2026\u{5E74}\u{5EA6}", Some(MatchKind::Plain)),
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
            (
                "\u{3007}\u{3007}",
                "\u{3007}\u{3007}\u{793E}",
                Some(MatchKind::Plain),
            ),
        ] {
            let search = KnowledgeSearch::new(query);
            assert_eq!(search.terms[0].best_in(text), expected, "{query} in {text}");
        }
    }

    #[test]
    fn knowledge_search_prefers_exact_full_matches_and_spans() {
        let card = KnowledgeSearch::new("card");
        assert_eq!(
            card.terms[0].find_snippet_match("discard a card here"),
            Some((true, 10..14))
        );
        let limits = KnowledgeSearch::new("limits");
        assert_eq!(
            limits.terms[0].find_snippet_match("preliminary limit and limits"),
            Some((true, 22..28))
        );
        let emp = KnowledgeSearch::new("employee employer");
        let single_near = emp.score("a", "employee\nother", 0).unwrap();
        let both_body = emp.score("b", "notes\nemployee and employer", 0).unwrap();
        assert!(both_body < single_near);
        let multi = KnowledgeSearch::new("when is the fridge cleared");
        let fridge = multi.score("a", "notes\nthe fridge is cleared", 0).unwrap();
        let filler = multi.score("b", "when is the\nbody", 0).unwrap();
        assert!(fridge < filler);
        let mut sparse = vec![9, 2, 1000, 3, 4];
        assert_eq!(
            decode_number_set(&encode_number_set(&mut sparse)),
            Some(vec![2, 3, 4, 9, 1000])
        );
        let mut dense: Vec<i64> = (1..=200).step_by(2).collect();
        let encoded = encode_number_set(&mut dense);
        assert!(encoded.starts_with("b:"));
        assert_eq!(decode_number_set(&encoded), Some(dense));
        assert_eq!(decode_number_set("1-999999"), None);
        assert_eq!(decode_number_set(""), None);
    }
}
