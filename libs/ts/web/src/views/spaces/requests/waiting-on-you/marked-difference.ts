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

const oneSpace = (text: string) => text.replace(/\s+/gu, " ").trim();

export const foldedDifference = /\(\d+ words unchanged\)/u;

/** The body's marked rows as one comparison, and a change of spacing alone as the server's marks. */
export function textChange(difference: readonly string[]) {
  const spacing: string[] = [];
  const body: { before: string; after: string }[] = [];
  for (const row of difference) {
    const { before, after, marked } = markedRevision(row);
    if (!marked) continue;
    // DiffView drops line breaks, so a change of spacing alone keeps the server's marks.
    if (oneSpace(before) === oneSpace(after)) spacing.push(row);
    else body.push({ before, after });
  }
  return {
    spacing,
    body: body.length
      ? {
          before: body.map(({ before }) => before).join("\n\n"),
          after: body.map(({ after }) => after).join("\n\n"),
        }
      : undefined,
  };
}
