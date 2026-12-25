import { foldLetters, matchesFoldedTerm } from "../../format/search-text";

export function matchesPersonName(name: string, query: string) {
  if (!query.trim()) return true;
  const prefix = foldLetters(query).trim();
  if (!prefix) return false;
  const normalizedName = foldLetters(name);
  if (normalizedName.startsWith(prefix)) return true;
  return matchesFoldedTerm(
    normalizedName.split(/[\s-]+/u),
    normalizedName,
    prefix,
  );
}
