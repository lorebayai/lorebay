use std::ops::Range;

use unicode_normalization::char::is_combining_mark;
use uuid::Uuid;

use crate::fold_letters;

// Servers must agree on these rules so pagination scores match across a fleet.
const WHOLE_WORD_MAX_CHARS: usize = 2;
const MIN_BASE_CHARS: usize = 3;
const START_MIN_CHARS: usize = 6;
const START_MAX_ADDED: usize = 2;
const MAX_BASES: usize = 5;
// Five fields pack into 61 bits (1 + 4 * 15), capping each weighted sum at 32,767.
const SCORE_SHIFT: u32 = 15;
const SCORE_FIELD_MAX: i64 = (1 << SCORE_SHIFT) - 1;

#[expect(
    clippy::arbitrary_source_item_ordering,
    reason = "variants order from weakest to strongest match"
)]
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum MatchKind {
    Start,
    Form,
    Plain,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct SearchHit {
    pub sort_key: i64,
    pub id: Uuid,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct TermMark {
    kind: MatchKind,
    near: bool,
    term: usize,
}

pub(super) struct Rarity {
    finding: Vec<bool>,
    weights: Vec<i64>,
}

#[derive(Clone, Copy)]
struct BaseSpan {
    prefix_len: usize,
    tail: &'static str,
}

#[derive(Clone, Copy)]
struct Bases {
    items: [BaseSpan; MAX_BASES],
    len: usize,
}

impl Bases {
    fn of(word: &str) -> Self {
        let mut bases = Self {
            items: [BaseSpan {
                prefix_len: 0,
                tail: "",
            }; MAX_BASES],
            len: 0,
        };
        push_base(word, word.len(), "", &mut bases);
        if let Some(stripped) = word
            .strip_suffix("'s")
            .or_else(|| word.strip_suffix("\u{2019}s"))
        {
            push_base(word, stripped.len(), "", &mut bases);
            push_ending_bases(word, stripped, &mut bases);
            return bases;
        }
        push_ending_bases(word, word, &mut bases);
        bases
    }

    fn slice(&self) -> &[BaseSpan] {
        &self.items[..self.len]
    }
}

pub(super) struct SearchTerm {
    bases: Bases,
    chars: usize,
    cjk: bool,
    needle: String,
    uses_forms: bool,
    whole_word: bool,
    word: String,
}

impl SearchTerm {
    fn new(word: String) -> Self {
        let chars = word.chars().count();
        let cjk = contains_cjk(&word);
        let has_alpha = word.chars().any(char::is_alphabetic);
        let whole_word = !cjk && has_alpha && chars <= WHOLE_WORD_MAX_CHARS;
        let uses_forms = !cjk && has_alpha && chars >= MIN_BASE_CHARS;
        let bases = Bases::of(&word);
        let needle = if uses_forms {
            // Every base starts within one char of its length; Start allows two chars removed.
            // E.g. "policy" -> "poli" (min(5, 4) = 4), "policies" -> "polic" (min(5, 6) = 5).
            let shortest = bases
                .slice()
                .iter()
                .map(|base| word[..base.prefix_len].chars().count() + base.tail.len())
                .min()
                .unwrap_or(chars);
            let prefix = shortest
                .saturating_sub(1)
                .min(chars.saturating_sub(2))
                .max(2);
            word.chars().take(prefix).collect()
        } else {
            word.clone()
        };
        Self {
            bases,
            chars,
            cjk,
            needle,
            uses_forms,
            whole_word,
            word,
        }
    }

    pub(super) fn find(&self, haystack: &str) -> Option<Range<usize>> {
        self.find_match(haystack).map(|(_, span)| span)
    }

    fn best_in(&self, haystack: &str) -> Option<MatchKind> {
        self.find_match(haystack).map(|(kind, _)| kind)
    }

    fn find_match(&self, haystack: &str) -> Option<(MatchKind, Range<usize>)> {
        let step = self.needle.chars().next()?.len_utf8();
        let mut best: Option<(MatchKind, Range<usize>)> = None;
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
            if best.as_ref().is_none_or(|(prev, _)| kind > *prev) {
                best = Some((kind, at..end));
            }
        }
        best
    }

    fn check_at(&self, haystack: &str, at: usize) -> Option<(MatchKind, usize)> {
        if self.cjk || (!self.whole_word && !self.uses_forms) {
            return Some((MatchKind::Plain, at + self.word.len()));
        }
        if !is_boundary(haystack[..at].chars().rev()) {
            return None;
        }
        if !self.uses_forms {
            let end = at + self.word.len();
            return is_boundary(haystack[end..].chars()).then_some((MatchKind::Plain, end));
        }
        let candidate = candidate_word(haystack, at);
        let end = at + candidate.len();
        if candidate == self.word {
            return Some((MatchKind::Plain, end));
        }
        let cand_bases = Bases::of(candidate);
        if self.shares_base(candidate, &cand_bases) {
            return Some((MatchKind::Form, end));
        }
        is_start_match(&self.word, self.chars, candidate).then_some((MatchKind::Start, end))
    }

    fn shares_base(&self, candidate: &str, cand_bases: &Bases) -> bool {
        self.bases.slice().iter().any(|&left| {
            cand_bases
                .slice()
                .iter()
                .any(|&right| base_eq(&self.word, left, candidate, right))
        })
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

    /// Records every typed word that matches one entry; empty when none match.
    pub(super) fn marks(
        &self,
        name_folded: &str,
        text_folded: &str,
        summary_newlines: usize,
    ) -> Vec<TermMark> {
        let (summary_folded, body_folded) = split_summary(text_folded, summary_newlines);
        let mut found = Vec::new();
        for (term_index, term) in self.terms.iter().enumerate() {
            let near_hit = term.best_in(name_folded).max(term.best_in(summary_folded));
            let body_hit = if near_hit == Some(MatchKind::Plain) {
                None
            } else {
                term.best_in(body_folded)
            };
            let Some(kind) = near_hit.max(body_hit) else {
                continue;
            };
            found.push(TermMark {
                kind,
                near: near_hit.is_some(),
                term: term_index,
            });
        }
        found
    }

    /// Computes common words and integer weights over the readable entries searched.
    pub(super) fn rarity<'a>(
        &self,
        entries: impl IntoIterator<Item = &'a [TermMark]>,
        percent: usize,
        min_entries: usize,
    ) -> Rarity {
        let mut count = 0_usize;
        let mut df = vec![0_usize; self.terms.len()];
        for entry in entries {
            count += 1;
            for mark in entry {
                df[mark.term] += 1;
            }
        }
        let enough = count >= min_entries;
        let mut finding: Vec<bool> = df
            .iter()
            .map(|&seen| !(enough && (seen as u128) * 100 > (count as u128) * (percent as u128)))
            .collect();
        if !finding.is_empty() && finding.iter().all(|&keep| !keep) {
            finding.fill(true);
        }
        let weights = df
            .into_iter()
            .map(|seen| {
                (count + 1)
                    .checked_div(seen)
                    .map_or(0, |ratio| i64::from(ratio.ilog2() + 1))
            })
            .collect();
        Rarity { finding, weights }
    }

    /// Returns a lower-is-better packed sort key, or `None` when no finding word matches.
    pub(super) fn sort_key(&self, rarity: &Rarity, marks: &[TermMark]) -> Option<i64> {
        if !marks.iter().any(|mark| rarity.finding[mark.term]) {
            return None;
        }
        let (mut matched, mut strong, mut near, mut plain) = (0_i64, 0_i64, 0_i64, 0_i64);
        let mut plain_count = 0_usize;
        for mark in marks {
            let weight = rarity.weights[mark.term];
            matched = matched.saturating_add(weight);
            if mark.kind >= MatchKind::Form {
                strong = strong.saturating_add(weight);
            }
            if mark.near {
                near = near.saturating_add(weight);
            }
            if mark.kind == MatchKind::Plain {
                plain = plain.saturating_add(weight);
                plain_count += 1;
            }
        }
        let all_plain = plain_count == self.terms.len();
        Some(pack_sort_key(all_plain, (matched, strong, near, plain)))
    }

    /// Picks the best line holding a finding word when any typed word matches only the body.
    pub(super) fn passage<'a>(
        &'a self,
        rarity: &Rarity,
        name_folded: &str,
        summary_folded: &str,
        content: &'a str,
    ) -> Option<(&'a str, &'a SearchTerm)> {
        let body_only: Vec<bool> = self
            .terms
            .iter()
            .map(|term| {
                term.best_in(name_folded).is_none() && term.best_in(summary_folded).is_none()
            })
            .collect();
        if !body_only.iter().any(|&flag| flag) {
            return None;
        }
        let mut triggered = false;
        let mut best: Option<(&'a str, LineMatch<'a>)> = None;
        for line in content.lines() {
            let folded = fold_letters(line);
            let (line_triggers, candidate) = self.score_line(rarity, &body_only, &folded);
            triggered |= line_triggers;
            if let Some(matched) = candidate
                && best
                    .as_ref()
                    .is_none_or(|(_, prev)| matched.rank > prev.rank)
            {
                best = Some((line, matched));
            }
        }
        triggered
            .then_some(best)
            .flatten()
            .map(|(line, matched)| (line, matched.anchor))
    }

    fn score_line(
        &self,
        rarity: &Rarity,
        body_only: &[bool],
        folded: &str,
    ) -> (bool, Option<LineMatch<'_>>) {
        let (mut finding_count, mut weight_sum, mut strong_count) = (0_usize, 0_i64, 0_usize);
        let mut line_triggers = false;
        let mut anchor: Option<((i64, usize, MatchKind), &SearchTerm)> = None;
        for (index, term) in self.terms.iter().enumerate() {
            let Some(kind) = term.best_in(folded) else {
                continue;
            };
            let weight = rarity.weights[index];
            if rarity.finding[index] {
                finding_count += 1;
            }
            weight_sum = weight_sum.saturating_add(weight);
            if kind >= MatchKind::Form {
                strong_count += 1;
            }
            line_triggers |= body_only[index];
            let anchor_rank = (weight, term.chars, kind);
            if anchor.as_ref().is_none_or(|(prev, _)| anchor_rank > *prev) {
                anchor = Some((anchor_rank, term));
            }
        }
        let candidate = (finding_count > 0)
            .then_some(anchor)
            .flatten()
            .map(|(_, term)| LineMatch {
                anchor: term,
                rank: (finding_count, weight_sum, strong_count),
            });
        (line_triggers, candidate)
    }
}

struct LineMatch<'a> {
    anchor: &'a SearchTerm,
    rank: (usize, i64, usize),
}

fn pack_sort_key(all_plain: bool, (matched, strong, near, plain): (i64, i64, i64, i64)) -> i64 {
    let exact = i64::from(all_plain);
    let m = matched.min(SCORE_FIELD_MAX);
    let s = strong.min(SCORE_FIELD_MAX);
    let n = near.min(SCORE_FIELD_MAX);
    let p = plain.min(SCORE_FIELD_MAX);
    -((exact << (SCORE_SHIFT * 4))
        | (m << (SCORE_SHIFT * 3))
        | (s << (SCORE_SHIFT * 2))
        | (n << SCORE_SHIFT)
        | p)
}

fn push_base(word: &str, prefix_len: usize, tail: &'static str, bases: &mut Bases) {
    let prefix = &word[..prefix_len];
    if prefix.chars().count() + tail.len() < MIN_BASE_CHARS {
        return;
    }
    let candidate = BaseSpan { prefix_len, tail };
    let seen = bases
        .slice()
        .iter()
        .any(|&b| base_eq(word, b, word, candidate));
    if !seen && bases.len < bases.items.len() {
        bases.items[bases.len] = candidate;
        bases.len += 1;
    }
}

fn push_ending_bases(full: &str, word: &str, bases: &mut Bases) {
    if !word.ends_with("ss")
        && let Some(stem) = word.strip_suffix('s')
    {
        push_base(full, stem.len(), "", bases);
    }
    if let Some(stem) = word.strip_suffix("es")
        && (stem.ends_with(['s', 'x', 'z', 'o']) || stem.ends_with("ch") || stem.ends_with("sh"))
    {
        push_base(full, stem.len(), "", bases);
    }
    if let Some(stem) = word
        .strip_suffix("ies")
        .or_else(|| word.strip_suffix("ied"))
    {
        push_base(full, stem.len(), "y", bases);
    }
    push_verb_bases(full, word, bases);
}

fn push_verb_bases(full: &str, word: &str, bases: &mut Bases) {
    let stem = if let Some(rest) = word.strip_suffix("ed") {
        if let Some(before_eed) = word.strip_suffix("eed")
            && !has_ascii_vowel(before_eed)
        {
            return;
        }
        rest
    } else if let Some(rest) = word.strip_suffix("ing") {
        rest
    } else {
        return;
    };
    if !has_ascii_vowel(stem) {
        return;
    }
    if ends_doubled(stem) {
        push_base(full, stem.len(), "", bases);
        push_base(full, stem.len() - 1, "", bases);
    } else if is_silent_e_stem(stem) {
        push_base(full, stem.len(), "e", bases);
    } else {
        push_base(full, stem.len(), "", bases);
        push_base(full, stem.len(), "e", bases);
    }
}

fn base_eq(left_word: &str, left: BaseSpan, right_word: &str, right: BaseSpan) -> bool {
    let left_prefix = &left_word[..left.prefix_len];
    let right_prefix = &right_word[..right.prefix_len];
    left_prefix.len() + left.tail.len() == right_prefix.len() + right.tail.len()
        && left_prefix
            .bytes()
            .chain(left.tail.bytes())
            .eq(right_prefix.bytes().chain(right.tail.bytes()))
}

fn is_ascii_vowel(ch: char) -> bool {
    matches!(ch, 'a' | 'e' | 'i' | 'o' | 'u' | 'y')
}

fn is_ascii_consonant(ch: char) -> bool {
    ch.is_ascii_alphabetic() && !is_ascii_vowel(ch)
}

fn has_ascii_vowel(text: &str) -> bool {
    text.chars().any(is_ascii_vowel)
}

fn ends_doubled(stem: &str) -> bool {
    let mut chars = stem.chars().rev();
    matches!(
        (chars.next(), chars.next()),
        (Some(last), Some(prev))
            if last == prev && matches!(last, 'b' | 'd' | 'g' | 'l' | 'm' | 'n' | 'p' | 'r' | 't')
    )
}

fn is_silent_e_stem(stem: &str) -> bool {
    let mut chars = stem.chars();
    match (chars.next(), chars.next(), chars.next(), chars.next()) {
        (Some(v), Some(c), None, None) => {
            is_ascii_vowel(v) && is_ascii_consonant(c) && !matches!(c, 'w' | 'x')
        }
        (Some(c1), Some(v), Some(c2), None) => {
            is_ascii_consonant(c1)
                && is_ascii_vowel(v)
                && is_ascii_consonant(c2)
                && !matches!(c2, 'w' | 'x')
        }
        _ => false,
    }
}

fn is_start_match(left: &str, left_chars: usize, right: &str) -> bool {
    let right_chars = right.chars().count();
    let (short, short_chars, long, long_chars) = if left_chars <= right_chars {
        (left, left_chars, right, right_chars)
    } else {
        (right, right_chars, left, left_chars)
    };
    short_chars >= START_MIN_CHARS
        && long_chars - short_chars <= START_MAX_ADDED
        && long.starts_with(short)
}

fn candidate_word(haystack: &str, at: usize) -> &str {
    let raw = &haystack[at..next_word_end(haystack, at)];
    let cut = raw
        .char_indices()
        .find_map(|(index, ch)| is_cjk(ch).then_some(index))
        .unwrap_or(raw.len());
    raw[..cut].trim_end_matches(is_apostrophe)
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

fn is_non_cjk_word_char(character: char) -> bool {
    is_word_char(character) && !is_cjk(character)
}

fn is_apostrophe(character: char) -> bool {
    matches!(character, '\'' | '\u{2019}')
}

fn is_boundary(mut chars: impl Iterator<Item = char>) -> bool {
    match chars.next() {
        None => true,
        Some(ch) if is_non_cjk_word_char(ch) => false,
        Some(ch) if is_apostrophe(ch) => {
            chars.next().is_none_or(|next| !is_non_cjk_word_char(next))
        }
        Some(_) => true,
    }
}

fn is_cjk(ch: char) -> bool {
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
}

fn contains_cjk(word: &str) -> bool {
    word.chars().any(is_cjk)
}

#[cfg(test)]
mod tests {
    use crate::fold_letters;

    use super::{KnowledgeSearch, MatchKind, split_search_words, split_summary};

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
            ("the", "other", None),
            ("cat", "cats", Some(MatchKind::Form)),
            ("cats", "cat", Some(MatchKind::Form)),
            ("api", "api\u{4ED5}\u{69D8}", Some(MatchKind::Plain)),
            ("foo", "foo'\u{4ED5}", Some(MatchKind::Plain)),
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
            ("fridge", "friday", None),
            ("charity", "charts", None),
            ("medical", "media", None),
            ("car", "card", None),
            ("caring", "car", None),
            ("notes", "not", None),
            ("booking", "booked", Some(MatchKind::Form)),
            ("stop", "stopped", Some(MatchKind::Form)),
            ("filing", "file", Some(MatchKind::Form)),
            ("boxes", "box", Some(MatchKind::Form)),
            ("rechnung", "rechnungen", Some(MatchKind::Start)),
            ("rechnungen", "rechnung", Some(MatchKind::Start)),
            ("intern", "internal", Some(MatchKind::Start)),
            ("approve", "approval", None),
            ("budget", "budgetary", None),
            ("abababac", "ababababac", None),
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
        assert_eq!(card.terms[0].find("discard a card here"), Some(10..14));
        let limits = KnowledgeSearch::new("limits");
        assert_eq!(
            limits.terms[0].find("preliminary limit and limits"),
            Some(22..28)
        );
        let emp = KnowledgeSearch::new("employee employer");
        let emp_entries = [
            emp.marks("a", "employee\nother", 0),
            emp.marks("b", "notes\nemployee and employer", 0),
        ];
        let emp_rarity = emp.rarity(emp_entries.iter().map(Vec::as_slice), 50, 10);
        let single_near = emp.sort_key(&emp_rarity, &emp_entries[0]).unwrap();
        let both_body = emp.sort_key(&emp_rarity, &emp_entries[1]).unwrap();
        assert!(both_body < single_near);
        let rare = KnowledgeSearch::new("the boiler");
        let rare_entries = [
            rare.marks("a", "the kettle", 0),
            rare.marks("b", "the door", 0),
            rare.marks("c", "the lights", 0),
            rare.marks("d", "boiler", 0),
        ];
        let rare_rarity = rare.rarity(rare_entries.iter().map(Vec::as_slice), 50, 10);
        let common_hit = rare.sort_key(&rare_rarity, &rare_entries[0]).unwrap();
        let rare_hit = rare.sort_key(&rare_rarity, &rare_entries[3]).unwrap();
        assert!(rare_hit < common_hit);
        let kind = KnowledgeSearch::new("intern boxes");
        let kind_entries = [
            kind.marks("internal", "other", 0),
            kind.marks("other", "notes\nbox", 0),
        ];
        let kind_rarity = kind.rarity(kind_entries.iter().map(Vec::as_slice), 50, 10);
        let start_near = kind.sort_key(&kind_rarity, &kind_entries[0]).unwrap();
        let form_body = kind.sort_key(&kind_rarity, &kind_entries[1]).unwrap();
        assert!(form_body < start_near);
        let common_rarity = rare.rarity(rare_entries.iter().map(Vec::as_slice), 50, 4);
        let quoted = rare.passage(
            &common_rarity,
            "boiler",
            "yearly service",
            "The check.\nBoiler serviced in May.",
        );
        assert_eq!(
            quoted.map(|(line, _)| line),
            Some("Boiler serviced in May.")
        );
    }
}
