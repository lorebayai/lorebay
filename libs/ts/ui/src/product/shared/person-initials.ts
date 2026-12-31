const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });
const words = new Intl.Segmenter(undefined, { granularity: "word" });
const hasLatinLetter = /\p{Script=Latin}/u;
const latinName = /^[\p{Script=Latin}\p{M}\p{P}\p{Zs}]+$/u;

function firstGrapheme(value: string): string {
  for (const { segment } of graphemes.segment(value)) {
    return segment;
  }
  return "";
}

/** Derives uppercase initials from the leading words of a person's name. */
export function personInitials(name: string, limit = 2): string {
  const trimmed = name.trim();
  if (!trimmed || limit <= 0) return "";
  const leading: string[] = [];
  for (const { segment, isWordLike } of words.segment(trimmed)) {
    if (!isWordLike) continue;
    leading.push(firstGrapheme(segment));
    if (leading.length === limit) break;
  }
  return (
    leading.length ? leading.join("") : firstGrapheme(trimmed)
  ).toUpperCase();
}

/**
 * Returns the first whitespace-delimited part of a Latin-script name that
 * contains spaces; names in other scripts stay whole.
 */
export function personFirstName(name: string): string {
  const trimmed = name.trim();
  if (!trimmed || !hasLatinLetter.test(trimmed) || !latinName.test(trimmed)) {
    return trimmed;
  }
  const parts = trimmed.split(/\s+/u);
  return parts.length > 1 ? (parts[0] ?? trimmed) : trimmed;
}
