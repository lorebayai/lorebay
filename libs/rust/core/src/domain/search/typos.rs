use std::collections::BTreeMap;
use std::mem::swap;

use super::SearchKind;
use super::read::Candidate;
use crate::repository::SearchRow;

/// A close name: its space order, mistakes, length, name and record.
type Ranked<'a> = (i32, usize, usize, &'a str, Candidate);

/// Words shorter than this must be typed exactly.
const TYPO_MIN_CHARS: usize = 4;
/// Words this long or longer may hold two mistakes.
const TWO_TYPOS_MIN_CHARS: usize = 8;
// A longer word is longer than any name typed by hand, and comparing it costs more.
const TYPO_MAX_CHARS: usize = 255;
const CLOSEST_PER_KIND: usize = 50;

pub(super) fn may_be_misspelled(words: &[&str]) -> bool {
    // A name must hold every word, so one word too long rules out them all.
    words
        .iter()
        .all(|word| word.chars().count() <= TYPO_MAX_CHARS)
        && words.iter().any(|word| takes_typos(word))
}

// A number or key that is one off names another record.
fn takes_typos(word: &str) -> bool {
    let number = word.strip_prefix(char::is_alphabetic).unwrap_or(word);
    word.chars().count() >= TYPO_MIN_CHARS && !number.chars().all(char::is_numeric)
}

/// Typed words to compare with names, reusing its buffers from one name to the next.
pub(in crate::domain) struct Typed<'a> {
    words: Vec<(&'a str, Vec<char>)>,
    text: Vec<char>,
    rows: [Vec<usize>; 3],
}

impl<'a> Typed<'a> {
    pub(in crate::domain) fn new(words: &'a [impl AsRef<str>]) -> Self {
        Self {
            words: words
                .iter()
                .map(|word| (word.as_ref(), word.as_ref().chars().collect()))
                .collect(),
            text: Vec::new(),
            rows: Default::default(),
        }
    }

    /// How many mistakes `name` needs to hold every word, or `None` when a word isn't in it.
    pub(in crate::domain) fn mistakes(&mut self, name: &str) -> Option<usize> {
        let Self { words, text, rows } = self;
        text.clear();
        text.extend(name.chars());
        words.iter().try_fold(0, |total, (word, letters)| {
            if name.contains(word) {
                return Some(total);
            }
            let allowed = if letters.len() < TWO_TYPOS_MIN_CHARS {
                1
            } else {
                2
            };
            if !takes_typos(word) || letters.len() > text.len() + allowed {
                return None;
            }
            substring_distance(letters, text, allowed, rows).map(|distance| total + distance)
        })
    }
}

/// The optimal string alignment distance from `word` to the closest substring of `text`, or
/// `None` past `allowed`.
fn substring_distance(
    word: &[char],
    text: &[char],
    allowed: usize,
    rows: &mut [Vec<usize>; 3],
) -> Option<usize> {
    for row in rows.iter_mut() {
        row.clear();
        row.resize(text.len() + 1, 0);
    }
    // Row `i` holds the distance from the word's first `i` characters to a substring ending
    // at each position, so an empty word starts anywhere at no cost.
    let [before, previous, current] = rows;
    let mut lowest_before = 0;
    for (i, &letter) in word.iter().enumerate() {
        current[0] = i + 1;
        let mut lowest = i + 1;
        for (j, &other) in text.iter().enumerate() {
            let substitution = previous[j] + usize::from(letter != other);
            let mut best = substitution.min(previous[j + 1] + 1).min(current[j] + 1);
            if i > 0 && j > 0 && letter == text[j - 1] && word[i - 1] == other {
                best = best.min(before[j - 1] + 1);
            }
            current[j + 1] = best;
            lowest = lowest.min(best);
        }
        // A later row builds only on the last two, so it can't come back within `allowed`.
        if lowest > allowed && lowest_before > allowed {
            return None;
        }
        lowest_before = lowest;
        swap(before, previous);
        swap(previous, current);
    }
    previous
        .iter()
        .copied()
        .min()
        .filter(|&best| best <= allowed)
}

/// The closest names of each kind: the current space's first and archived ones last, then by
/// mistakes, length and name.
pub(super) fn closest(words: &[String], rows: Vec<SearchRow>) -> Vec<(SearchKind, Vec<Candidate>)> {
    let mut kinds: BTreeMap<&str, Vec<Ranked<'_>>> = BTreeMap::new();
    let mut typed = Typed::new(words);
    for row in &rows {
        if let Some(distance) = typed.mistakes(&row.name) {
            let candidate = Candidate {
                id: row.object_id,
                space_id: row.space_id,
            };
            let key = (row.space_order, distance, row.name.chars().count());
            kinds
                .entry(&row.kind)
                .or_default()
                .push((key.0, key.1, key.2, &row.name, candidate));
        }
    }
    kinds
        .into_iter()
        .filter_map(|(kind, mut matches)| {
            matches.sort_unstable_by_key(|&(space, distance, length, name, candidate)| {
                (space, distance, length, name, candidate.id)
            });
            let candidates = matches
                .into_iter()
                .take(CLOSEST_PER_KIND)
                .map(|matched| matched.4)
                .collect();
            Some((SearchKind::from_stored(kind)?, candidates))
        })
        .collect()
}
