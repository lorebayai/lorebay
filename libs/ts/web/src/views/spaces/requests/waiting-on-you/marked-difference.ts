const mark = /\\(\\|\{\+|\+\}|\[-|-\])|\{\+|\+\}|\[-|-\]/gu;

/** Reads `{+added+}` and `[-removed-]` marks, escaped with a backslash, as the text on each side; `marked` is false for a row without any. */
export function markedRevision(text: string) {
  const sides = { before: "", after: "", marked: false };
  let open: "{+" | "[-" | undefined;
  let start = 0;
  function write(words: string) {
    for (const side of ["before", "after"] as const) {
      if (open === (side === "before" ? "{+" : "[-")) continue;
      // A mark missing from this side leaves two spaces where it was; keep one.
      const repeated = sides[side].endsWith(" ") && words.startsWith(" ");
      sides[side] += repeated ? words.slice(1) : words;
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
    else write(token);
  }
  write(text.slice(start));
  return sides;
}
