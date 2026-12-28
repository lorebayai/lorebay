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
    // Cache the boundaries for drafts with many unfinished destinations.
    parentheses ??= closingParentheses(text);
    const close = parentheses.get(start - 1);
    if (
      close !== undefined &&
      allowEntryPath &&
      text.startsWith("entry:", start)
    )
      return close;
    if (next < start) {
      delimiter.lastIndex = start;
      next = delimiter.exec(text)?.index ?? text.length;
    }
    const first = next > start && text[next] === ")" ? next : -1;
    // Balanced parentheses belong to the address; an unbalanced one ends at the first ")".
    return first >= 0 &&
      close !== undefined &&
      !/\s/u.test(text.slice(first, close))
      ? close
      : first;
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
export function wholeLink(text: string) {
  const opening = /^(!?)\[([^\[\]]*)\]\(/u.exec(text);
  if (!opening) return;
  const start = opening[0].length;
  const end = linkDestinationEnd(text)(start, !opening[1]);
  if (end !== text.length - 1) return;
  return {
    image: opening[1],
    label: opening[2],
    target: text.slice(start, end),
  };
}

export const bareAddress = /https?:\/\/(?:[^\s<>()]|\([^\s<>()]*\))+/.source;
// A review's address also ends where a link or an image opens.
export const reviewedAddress =
  /https?:\/\/(?:(?!!?\[[^\[\]]*\]\()[^\s<>()]|\([^\s<>()]*\))+/.source;
