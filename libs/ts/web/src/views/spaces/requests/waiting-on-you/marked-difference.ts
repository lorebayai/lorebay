const mark = /\\(\\|\{\+|\+\}|\[-|-\])|\{\+|\+\}|\[-|-\]/gu;

/** Reads `{+added+}` and `[-removed-]` marks, escaped with a backslash, as the text on each side; `marked` is false for a row without any. */
export function markedRevision(text: string) {
  const sides = { before: "", after: "", marked: false };
  const skipped = { before: false, after: false };
  let open: "{+" | "[-" | undefined;
  let start = 0;
  function write(words: string) {
    if (!words) return;
    for (const side of ["before", "after"] as const) {
      if (open === (side === "before" ? "{+" : "[-")) {
        skipped[side] = true;
        continue;
      }
      // A mark missing from this side leaves two spaces or line breaks where it was; keep one.
      const gap = words[0];
      const repeated =
        skipped[side] &&
        (gap === " " || gap === "\n") &&
        sides[side].endsWith(gap);
      sides[side] += repeated ? words.slice(1) : words;
      skipped[side] = false;
    }
  }
  for (const found of text.matchAll(mark)) {
    const [token, escaped] = found;
    write(text.slice(start, found.index));
    start = found.index + token.length;
    if (escaped) write(escaped);
    else if (!open && (token === "{+" || token === "[-")) {
      open = token;
      sides.marked = true;
    } else if (open && token === (open === "{+" ? "+}" : "-]"))
      open = undefined;
    // The server escapes only two-character marks, so a lone `{` or `[` ending the text arrives as `{+{+}`.
    else if (token === open && text[start] === (open === "{+" ? "}" : "]")) {
      write(token.slice(0, 1));
      open = undefined;
      start += 1;
    } else write(token);
  }
  write(text.slice(start));
  return sides;
}
