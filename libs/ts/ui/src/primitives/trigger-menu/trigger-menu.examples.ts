import { foldLetters, matchesFoldedTerm } from "../../format/search-text";

export function matchesPersonName(name: string, query: string) {
  const normalizedName = foldLetters(name);
  const prefix = foldLetters(query).trim();
  if (!prefix) return true;
  if (normalizedName.startsWith(prefix)) return true;
  return matchesFoldedTerm(
    normalizedName.split(/[\s-]+/u),
    normalizedName,
    prefix,
  );
}
