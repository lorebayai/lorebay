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
const CLOSEST_PER_KIND: usize = 50;

pub(super) fn may_be_misspelled(words: &[&str]) -> bool {
    words
        .iter()
        .any(|word| word.chars().count() >= TYPO_MIN_CHARS)
}

/// How many mistakes `name` needs to hold every word, or `None` when a word isn't in it.
pub(super) fn mistakes(words: &[impl AsRef<str>], name: &str) -> Option<usize> {
    let text = name.chars().collect::<Vec<_>>();
    words.iter().try_fold(0, |total, word| {
        let word = word.as_ref();
        let length = word.chars().count();
        if length < TYPO_MIN_CHARS {
            return name.contains(word).then_some(total);
        }
        if name.contains(word) {
            return Some(total);
        }
        let allowed = if length < TWO_TYPOS_MIN_CHARS { 1 } else { 2 };
        let distance = substring_distance(&word.chars().collect::<Vec<_>>(), &text);
        (distance <= allowed).then_some(total + distance)
    })
}

/// The optimal string alignment distance from `word` to the closest substring of `text`.
fn substring_distance(word: &[char], text: &[char]) -> usize {
    // Row `i` holds the distance from the word's first `i` characters to a substring ending
    // at each position, so an empty word starts anywhere at no cost.
    let mut before = vec![0; text.len() + 1];
    let mut previous = vec![0; text.len() + 1];
    let mut current = vec![0; text.len() + 1];
    for (i, &letter) in word.iter().enumerate() {
        current[0] = i + 1;
        for (j, &other) in text.iter().enumerate() {
            let substitution = previous[j] + usize::from(letter != other);
            let mut best = substitution.min(previous[j + 1] + 1).min(current[j] + 1);
            if i > 0 && j > 0 && letter == text[j - 1] && word[i - 1] == other {
                best = best.min(before[j - 1] + 1);
            }
            current[j + 1] = best;
        }
        swap(&mut before, &mut previous);
        swap(&mut previous, &mut current);
    }
    previous.into_iter().min().unwrap_or(word.len())
}

/// The closest names of each kind: the current space's first and archived ones last, then by
/// mistakes, length and name.
pub(super) fn closest(words: &[String], rows: Vec<SearchRow>) -> Vec<(SearchKind, Vec<Candidate>)> {
    let mut kinds: BTreeMap<&str, Vec<Ranked<'_>>> = BTreeMap::new();
    for row in &rows {
        if let Some(distance) = mistakes(words, &row.name) {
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
