import { foldLetters, matchesFoldedTerm } from "../../format/search-text";

const wordSegmenter = new Intl.Segmenter(undefined, { granularity: "word" });
const wordRunPattern = /[\p{L}\p{N}][\p{L}\p{N}\p{M}]*/gu;

function segmentedWords(folded: string): string[] {
  const words: string[] = [];
  for (const run of folded.match(wordRunPattern) ?? []) {
    for (const { segment, isWordLike } of wordSegmenter.segment(run)) {
      if (isWordLike) words.push(segment);
    }
  }
  return words;
}

export function foldSearchText(value: string) {
  return foldLetters(value);
}

/** Splits folded text into searchable words for matching and highlighting. */
export function searchWords(value: string): string[] {
  return segmentedWords(foldLetters(value));
}

/** Every query word must start a word in the candidate, or match anywhere in an unspaced script. */
export function matchesSearchWords(
  text: string,
  queryWords: readonly string[],
): boolean {
  const foldedText = foldLetters(text);
  const candidates = segmentedWords(foldedText);
  return queryWords.every((term) =>
    matchesFoldedTerm(candidates, foldedText, term),
  );
}
