import type { ReactNode } from "react";

function nextMatch(text: string, terms: readonly string[], from: number) {
  return terms
    .map((term) => ({ start: text.indexOf(term, from), length: term.length }))
    .filter((match) => match.start !== -1)
    .toSorted((a, b) => a.start - b.start || b.length - a.length)[0];
}

/** Lets a long key, path or type name wrap at `.`, `_`, `/`, `:` and camel-case words. */
export function breakable(text: string): ReactNode[] {
  return text
    .split(/(?<=[._/]|:(?!:)|[a-z](?=[A-Z]))/)
    .flatMap((piece, i) => (i ? [<wbr key={i} />, piece] : [piece]));
}

/** `terms` are lowercase and not empty. */
export default function Marked({
  text,
  terms,
  wraps = false,
}: {
  text: string;
  terms: readonly string[];
  wraps?: boolean;
}): ReactNode {
  const shown = (from: number, to?: number) =>
    wraps ? breakable(text.slice(from, to)) : text.slice(from, to);
  const lower = text.toLowerCase();
  const parts: ReactNode[] = [];
  let at = 0;
  let match = nextMatch(lower, terms, at);
  while (match) {
    const end = match.start + match.length;
    parts.push(
      shown(at, match.start),
      <strong key={match.start}>{shown(match.start, end)}</strong>,
    );
    at = end;
    match = nextMatch(lower, terms, at);
  }
  parts.push(shown(at));
  return <>{parts}</>;
}
