export function foldSearchText(value: string) {
  return value
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/gu, "")
    .normalize("NFC")
    .toLowerCase();
}

/** Normalizes the query before both matching and marking its word prefixes. */
export function searchWords(value: string): string[] {
  return foldSearchText(value).match(/[\p{L}\p{N}][\p{L}\p{N}\p{M}]*/gu) ?? [];
}

/** Every query word must start a word in the candidate. */
export function matchesSearchWords(
  text: string,
  queryWords: readonly string[],
): boolean {
  const candidates = searchWords(text);
  return queryWords.every((term) =>
    candidates.some((word) => word.startsWith(term)),
  );
}
