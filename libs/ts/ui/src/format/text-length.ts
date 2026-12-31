const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Counts Unicode scalar values, the unit used by server text limits. */
export function scalarLength(value: string): number {
  return Array.from(value).length;
}

/** Returns a prefix within the scalar limit, ending at a grapheme boundary. */
export function clipToScalars(text: string, limit: number): string {
  let used = 0;
  for (const { segment, index } of graphemes.segment(text)) {
    used += scalarLength(segment);
    if (used > limit) return text.slice(0, index);
  }
  return text;
}

/** Clips the edited span within a scalar limit, preserving surrounding text. */
export function preserveEdgesWithinLimit(
  previous: string,
  next: string,
  limit: number,
): string {
  const nextLength = scalarLength(next);
  if (nextLength <= limit || nextLength < scalarLength(previous)) return next;

  const before = Array.from(
    graphemes.segment(previous),
    ({ segment }) => segment,
  );
  const after = Array.from(graphemes.segment(next), ({ segment }) => segment);
  let start = 0;
  while (start < before.length && before[start] === after[start]) start++;
  let end = 0;
  while (
    end < before.length - start &&
    end < after.length - start &&
    before[before.length - 1 - end] === after[after.length - 1 - end]
  ) {
    end++;
  }
  const prefix = after.slice(0, start).join("");
  const suffix = after.slice(after.length - end).join("");
  const remaining = limit - scalarLength(prefix) - scalarLength(suffix);
  if (remaining < 0) return previous;
  const inserted = after.slice(start, after.length - end).join("");
  const clipped = clipToScalars(inserted, remaining);
  const original = before.slice(start, before.length - end).join("");
  // An insertion can extend a grapheme or join its neighbors. Reject clipping
  // that would remove text already present in that span.
  if (
    scalarLength(original) <= remaining &&
    isInsertion(original, inserted) &&
    !isInsertion(original, clipped)
  ) {
    return previous;
  }
  return prefix + clipped + suffix;
}

function isInsertion(original: string, edited: string): boolean {
  if (original.length > edited.length) return false;
  let start = 0;
  while (start < original.length && original[start] === edited[start]) start++;
  return edited.endsWith(original.slice(start));
}
