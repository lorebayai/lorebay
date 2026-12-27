function closingParentheses(text: string) {
  const byOpening = new Map<number, number>();
  const openings: number[] = [];
  for (const { 0: mark, index } of text.matchAll(/[()\r\n]/g)) {
    if (mark === "(") openings.push(index);
    else if (mark === ")") {
      const opening = openings.pop();
      if (opening !== undefined) byOpening.set(opening, index);
    } else openings.length = 0;
  }
  return byOpening;
}

export function linkDestinationEnd(text: string) {
  const delimiter = /[)\s]/g;
  let next = -1;
  let parentheses: Map<number, number> | undefined;
  return (start: number, allowEntryPath = true) => {
    if (allowEntryPath && text.startsWith("entry:", start)) {
      // An unfinished draft can have many open destinations on one line.
      parentheses ??= closingParentheses(text);
      const close = parentheses.get(start - 1);
      if (close !== undefined) return close;
    }
    if (next < start) {
      delimiter.lastIndex = start;
      next = delimiter.exec(text)?.index ?? text.length;
    }
    return next > start && text[next] === ")" ? next : -1;
  };
}

export function* markdownLinks(markdown: string) {
  const prose = markdown.replace(/```[\s\S]*?(?:```|$)|`[^`]*`/g, "");
  const findEnd = linkDestinationEnd(prose);
  const labels = /(?<!!)\[([^\[\]]+)\]\(/g;
  for (let match = labels.exec(prose); match; match = labels.exec(prose)) {
    const name = match[1];
    const start = labels.lastIndex;
    const end = findEnd(start);
    if (name === undefined || end < 0) continue;
    labels.lastIndex = end + 1;
    yield { name, target: prose.slice(start, end) };
  }
}
export const inlineLink =
  /(!?)\[([^\[\]]*)\]\((<[^>\n]+>|entry:[^()\n]+|(?:[^()\s]|\([^()\s]*\))+)\)/u;

export const bareAddress = /https?:\/\/(?:[^\s<>()]|\([^\s<>()]*\))+/.source;
