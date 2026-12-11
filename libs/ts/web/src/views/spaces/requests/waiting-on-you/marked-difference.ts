const mark = /\\(\\|\{\+|\+\}|\[-|-\])|\{\+|\+\}|\[-|-\]/gu;

/** Reads `{+added+}` and `[-removed-]` marks, escaped with a backslash, as each side's exact text; `marked` is false for a row without any. */
export function markedRevision(text: string) {
  const sides = { before: "", after: "", marked: false };
  let open: "{+" | "[-" | undefined;
  let start = 0;
  function write(words: string) {
    if (open !== "{+") sides.before += words;
    if (open !== "[-") sides.after += words;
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
