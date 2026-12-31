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
  let remaining = limit - scalarLength(prefix) - scalarLength(suffix);
  if (remaining < 0) return previous;
  let edited = "";
  for (const [offset, segment] of after
    .slice(start, after.length - end)
    .entries()) {
    const length = scalarLength(segment);
    if (length > remaining) {
      const index = start + offset;
      const original = index < before.length - end ? before[index] : undefined;
      if (
        original &&
        segment.startsWith(original) &&
        scalarLength(original) <= remaining
      ) {
        edited += original;
      }
      break;
    }
    edited += segment;
    remaining -= length;
  }
  return prefix + edited + suffix;
}
