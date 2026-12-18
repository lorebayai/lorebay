const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

function firstGrapheme(value: string): string {
  for (const { segment } of graphemes.segment(value)) {
    return segment;
  }
  return "";
}

/** Derives uppercase initials from the leading words of a person's name. */
export function personInitials(name: string, limit = 2): string {
  const words = name.trim().split(/\s+/u).filter(Boolean);
  if (!words.length) return "";
  return words.slice(0, limit).map(firstGrapheme).join("").toLocaleUpperCase();
}
