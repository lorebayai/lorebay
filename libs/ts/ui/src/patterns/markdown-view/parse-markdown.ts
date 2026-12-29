type MarkdownItem = { line: number; text: string };
type MarkdownRow = { line: number; cells: string[] };

export type MarkdownBlock =
  | { line: number; kind: "heading"; depth: number; text: string }
  | { line: number; kind: "paragraph" | "quote" | "code"; text: string }
  | { line: number; kind: "bullet-list"; items: MarkdownItem[] }
  | { line: number; kind: "ordered-list"; items: MarkdownItem[]; start: number }
  | { line: number; kind: "table"; columns: string[]; rows: MarkdownRow[] };

const heading = /^(#{1,3})\s+(.*)$/;
const bullet = /^\s*[-*]\s+/;
const ordered = /^\s*(\d+)[.)]\s+/;
const quote = /^>\s?/;
const fence = /^```/;
const pipe = /^\s*\|/;

export function orderedListStart(line: string): number | undefined {
  const marker = ordered.exec(line)?.[1];
  if (marker === undefined) return undefined;
  const start = Number(marker);
  // The HTML list start is a signed 32-bit integer.
  return start <= 2_147_483_647 ? start : 1;
}

function cells(line: string): string[] {
  return line
    .trim()
    .replace(/^\||\|$/g, "")
    .split("|")
    .map((cell) => cell.trim());
}

function startsTable(line: string, nextLine: string | undefined): boolean {
  return (
    pipe.test(line) &&
    nextLine !== undefined &&
    cells(nextLine).every((cell) => /^:?-{2,}:?$/.test(cell))
  );
}

export function parseMarkdown(markdown: string): MarkdownBlock[] {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  const blocks: MarkdownBlock[] = [];
  let cursor = 0;

  function takeWhile(matches: (text: string, line: number) => boolean) {
    const result: MarkdownItem[] = [];
    let text = lines[cursor];
    while (text !== undefined && matches(text, cursor)) {
      result.push({ line: cursor++, text });
      text = lines[cursor];
    }
    return result;
  }

  for (
    let current = lines[cursor];
    current !== undefined;
    current = lines[cursor]
  ) {
    const line = cursor++;
    if (!current.trim()) continue;

    const headingMatch = heading.exec(current);
    if (headingMatch?.[1] && headingMatch[2] !== undefined) {
      blocks.push({
        line,
        kind: "heading",
        depth: headingMatch[1].length - 1,
        text: headingMatch[2],
      });
      continue;
    }

    if (fence.test(current)) {
      const code = takeWhile((text) => !fence.test(text));
      blocks.push({
        line,
        kind: "code",
        text: code.map(({ text }) => text).join("\n"),
      });
      if (cursor < lines.length) cursor++;
      continue;
    }

    if (quote.test(current)) {
      const lines = [
        { line, text: current },
        ...takeWhile((text) => quote.test(text)),
      ];
      const text = lines.map(({ text }) => text.replace(quote, "")).join(" ");
      blocks.push({ line, kind: "quote", text });
      continue;
    }

    const start = orderedListStart(current);
    const listMarker =
      start !== undefined ? ordered : bullet.test(current) ? bullet : undefined;
    if (listMarker) {
      const lines = [
        { line, text: current },
        ...takeWhile((text) => listMarker.test(text)),
      ];
      const items = lines.map(({ line, text }) => ({
        line,
        text: text.replace(listMarker, ""),
      }));
      blocks.push(
        start === undefined
          ? { line, kind: "bullet-list", items }
          : { line, kind: "ordered-list", items, start },
      );
      continue;
    }

    if (startsTable(current, lines[cursor])) {
      cursor++;
      const columns = cells(current);
      const rows = takeWhile((text) => pipe.test(text)).map(
        ({ line, text }) => ({
          line,
          cells: cells(text),
        }),
      );
      blocks.push({ line, kind: "table", columns, rows });
      continue;
    }

    const rest = takeWhile(
      (text, index) =>
        Boolean(text.trim()) &&
        !heading.test(text) &&
        !fence.test(text) &&
        !quote.test(text) &&
        !bullet.test(text) &&
        !ordered.test(text) &&
        !startsTable(text, lines[index + 1]),
    );
    const text = [current, ...rest.map(({ text }) => text)]
      .map((line) => line.trim())
      .join(" ");
    blocks.push({ line, kind: "paragraph", text });
  }

  return blocks;
}

/** Finds invisible spacing that the Markdown parser consumed as syntax. */
export function losesMarkdownSpacing(
  source: string,
  parsed?: readonly MarkdownBlock[],
) {
  const spacing = (text: string) => text.match(/[^\S \t\r\n]/gu) ?? [];
  const original = spacing(source);
  return (
    original.length > 0 &&
    original.join("") !==
      (parsed ?? parseMarkdown(source))
        .flatMap((block) => {
          if ("text" in block) return spacing(block.text);
          if ("items" in block)
            return block.items.flatMap(({ text }) => spacing(text));
          return [
            ...block.columns.flatMap(spacing),
            ...block.rows.flatMap(({ cells }) => cells.flatMap(spacing)),
          ];
        })
        .join("")
  );
}
