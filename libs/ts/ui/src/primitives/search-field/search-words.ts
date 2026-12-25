import { foldLetters, matchesFoldedTerm } from "../../format/search-text";

export function foldSearchText(value: string) {
  return foldLetters(value);
}

/** Normalizes the query before both matching and marking its word prefixes. */
export function searchWords(value: string): string[] {
  return foldLetters(value).match(/[\p{L}\p{N}][\p{L}\p{N}\p{M}]*/gu) ?? [];
}

/** Every query word must start a word in the candidate, or match anywhere in an unspaced script. */
export function matchesSearchWords(
  text: string,
  queryWords: readonly string[],
): boolean {
  const foldedText = foldLetters(text);
  const candidates = foldedText.match(/[\p{L}\p{N}][\p{L}\p{N}\p{M}]*/gu) ?? [];
  return queryWords.every((term) =>
    matchesFoldedTerm(candidates, foldedText, term),
  );
}
