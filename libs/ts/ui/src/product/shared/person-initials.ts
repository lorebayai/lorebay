const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });
const words = new Intl.Segmenter(undefined, { granularity: "word" });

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
