import {
  bareAddress,
  linkDestinationEnd,
  wholeLink,
} from "../markdown-view/link-destination";
import { parseMarkdown } from "../markdown-view/parse-markdown";
import {
  fenceMetadata,
  hasFenceMetadata,
  sourceMarks,
  sourceSyntax,
} from "../markdown-view/review-text";

type Match = { before: number; after: number };

const maxAlignmentCells = 250_000;

type AlignmentBudget = { remaining: number };

function matchingItems(
  before: readonly string[],
  after: readonly string[],
  budget: AlignmentBudget,
) {
  const matches: Match[] = [];
  let start = 0;
  let beforeEnd = before.length;
  let afterEnd = after.length;

  while (
    start < beforeEnd &&
    start < afterEnd &&
    before[start] === after[start]
  ) {
    matches.push({ before: start, after: start });
    start++;
  }
  while (
    beforeEnd > start &&
    afterEnd > start &&
    before[beforeEnd - 1] === after[afterEnd - 1]
  ) {
    beforeEnd--;
    afterEnd--;
  }

  const rows = beforeEnd - start;
  const columns = afterEnd - start;
  const stride = columns + 1;
  const cells = (rows + 1) * stride;
  if (rows && columns && cells <= budget.remaining) {
    budget.remaining -= cells;
    const ids = new Map<string, number>();
    function id(text: string) {
      const existing = ids.get(text);
      if (existing !== undefined) return existing;
      const next = ids.size;
      ids.set(text, next);
      return next;
    }

    const left = before.slice(start, beforeEnd).map(id);
    const right = after.slice(start, afterEnd).map(id);
    const lengths = new Uint32Array(cells);
    for (let row = rows - 1; row >= 0; row--) {
      for (let column = columns - 1; column >= 0; column--) {
        const offset = row * stride + column;
        lengths[offset] =
          left[row] === right[column]
            ? (lengths[offset + stride + 1] ?? 0) + 1
            : Math.max(lengths[offset + stride] ?? 0, lengths[offset + 1] ?? 0);
      }
    }

    let row = 0;
    let column = 0;
    while (row < rows && column < columns) {
      const offset = row * stride + column;
      if (left[row] === right[column]) {
        matches.push({ before: start + row++, after: start + column++ });
      } else if (
        (lengths[offset + stride] ?? 0) >= (lengths[offset + 1] ?? 0)
      ) {
        row++;
      } else {
        column++;
      }
    }
  } else if (rows && columns) {
    // Large rewrites use ordered anchors so exact alignment cannot monopolize rendering.
    const positions = new Map<string, { indices: number[]; cursor: number }>();
    for (let index = start; index < afterEnd; index++) {
      const text = after[index];
      if (text === undefined) continue;
      const occurrence = positions.get(text);
      if (occurrence) occurrence.indices.push(index);
      else positions.set(text, { indices: [index], cursor: 0 });
    }

    let nextAfter = start;
    for (
      let beforeIndex = start;
      beforeIndex < beforeEnd && nextAfter < afterEnd;
      beforeIndex++
    ) {
      const text = before[beforeIndex];
      const occurrence = text === undefined ? undefined : positions.get(text);
      if (!occurrence) continue;
      let afterIndex = occurrence.indices[occurrence.cursor];
      while (afterIndex !== undefined && afterIndex < nextAfter) {
        afterIndex = occurrence.indices[++occurrence.cursor];
      }
      if (afterIndex !== undefined) {
        matches.push({ before: beforeIndex, after: afterIndex });
        nextAfter = afterIndex + 1;
        occurrence.cursor++;
      }
    }
  }

  for (let index = 0; beforeEnd + index < before.length; index++) {
    matches.push({ before: beforeEnd + index, after: afterEnd + index });
  }
  return matches;
}

const heading = /^(#{1,3})\s+/u;
const listItem = /^\s*([-*]|\d+[.)])\s+/u;
const quote = /^>\s?/u;
const fence = /^```/u;
const table = /^\s*\|/u;

type BlockKind =
  "heading" | "item" | "quote" | "code" | "table" | "paragraph" | "source";

type Block = {
  kind: BlockKind;
  source: string;
  text: string;
  lines: number;
};

function blockKind(line: string): BlockKind {
  if (heading.test(line)) return "heading";
  if (listItem.test(line)) return "item";
  if (quote.test(line)) return "quote";
  if (fence.test(line)) return "code";
  if (table.test(line)) return "table";
  return "paragraph";
}

function blocks(markdown: string): Block[] {
  const lines = markdown.replace(/\r\n?/g, "\n").split("\n");
  const result: Block[] = [];
  let cursor = 0;
  for (
    let current = lines[cursor];
    current !== undefined;
    current = lines[cursor]
  ) {
    const start = cursor++;
    if (!current.trim()) continue;
    const kind = blockKind(current);

    if (kind === "code") {
      while (cursor < lines.length && !fence.test(lines[cursor] ?? ""))
        cursor++;
      const text = lines.slice(start + 1, cursor).join("\n");
      if (cursor < lines.length) cursor++;
      result.push({
        kind,
        source: lines.slice(start, cursor).join("\n"),
        text,
        lines: cursor - start,
      });
      continue;
    }

    if (kind === "quote" || kind === "table" || kind === "paragraph") {
      let next = lines[cursor];
      while (next?.trim() && blockKind(next) === kind) {
        cursor++;
        next = lines[cursor];
      }
    }

    const source = lines.slice(start, cursor).join("\n");
    const text =
      kind === "heading"
        ? source.replace(heading, "")
        : kind === "item"
          ? source.replace(listItem, "")
          : kind === "quote"
            ? source.replace(/^>\s?/gmu, "").replaceAll("\n", " ")
            : kind === "paragraph"
              ? source.replaceAll("\n", " ")
              : source;
    result.push({
      kind,
      source,
      text,
      lines: kind === "paragraph" ? 1 : cursor - start,
    });
  }
  return result;
}

export function blockMarkdown(blocks: readonly Block[]) {
  return blocks
    .map((block, index) => {
      const separator =
        index && block.kind === "item" && blocks[index - 1]?.kind === "item"
          ? "\n"
          : "\n\n";
      return index ? separator + block.source : block.source;
    })
    .join("");
}

type Span =
  { same: string } | { removed: string; added: string; addressOnly?: true };

// Keep formatted inline spans together so each run can render its Markdown safely.
const word =
  /!?\[[^\[\]]*\]\([^()[\]\s]*\)|\*\*[^*]+\*\*|\*[^*\n]+\*|`[^`]+`|[$#@]?[\p{L}\p{N}]+(?:['’.,:/-][\p{L}\p{N}]+)*%?|\s+|\S/gu;
const sourceWord = new RegExp(
  `[${sourceMarks}]|\\s+|[^\\s${sourceMarks}]+`,
  "gu",
);
const proseWord = `(!?)\\[[^\\[\\]]*\\]\\(|${bareAddress}|${word.source}`;

// A link is one token, ending where the reader ends it.
function markdownWords(text: string) {
  const words = new RegExp(proseWord, "giu");
  const findEnd = linkDestinationEnd(text);
  const tokens: string[] = [];
  for (let match = words.exec(text); match; match = words.exec(text)) {
    const [token, image] = match;
    if (image === undefined) {
      tokens.push(token);
      continue;
    }
    const end = findEnd(words.lastIndex, !image);
    words.lastIndex = end < 0 ? match.index + 1 : end + 1;
    tokens.push(text.slice(match.index, words.lastIndex));
  }
  return tokens;
}

function linkLabel(token: string) {
  const link = wholeLink(token);
  return link ? `${link.image ?? ""}[${link.label ?? ""}]` : token;
}

function wordDiff(
  before: string,
  after: string,
  budget: AlignmentBudget,
  words = (text: string): string[] => text.match(word) ?? [],
): Span[] {
  const markdown = words === markdownWords;
  const left = words(before);
  const right = words(after);
  const matches = markdown
    ? matchingItems(left.map(linkLabel), right.map(linkLabel), budget)
    : matchingItems(left, right, budget);
  matches.push({ before: left.length, after: right.length });
  const spans: Span[] = [];
  let i = 0;
  let j = 0;

  for (const [index, match] of matches.entries()) {
    const removed = left.slice(i, match.before).join("");
    const added = right.slice(j, match.after).join("");
    if (removed || added) spans.push({ removed, added });
    const same = left[match.before];
    const next = matches[index + 1];
    const preceding = spans.at(-1);

    const replacement = right[match.after];
    if (
      same !== undefined &&
      replacement !== undefined &&
      same !== replacement
    ) {
      spans.push({ removed: same, added: replacement, addressOnly: true });
    } else if (same !== undefined) {
      if (
        preceding &&
        "removed" in preceding &&
        !preceding.addressOnly &&
        /^\s+$/u.test(same) &&
        next &&
        (next.before > match.before + 1 || next.after > match.after + 1)
      ) {
        // A shared space between edits belongs to both redline runs.
        preceding.removed += same;
        preceding.added += same;
      } else {
        spans.push({ same });
      }
    }
    i = match.before + 1;
    j = match.after + 1;
  }

  const merged: Span[] = [];
  for (const span of spans) {
    const previous = merged.at(-1);
    if (previous && "same" in previous && "same" in span) {
      previous.same += span.same;
    } else if (
      previous &&
      "removed" in previous &&
      "removed" in span &&
      !previous.addressOnly &&
      !span.addressOnly
    ) {
      previous.removed += span.removed;
      previous.added += span.added;
    } else {
      merged.push(span);
    }
  }
  return merged;
}

export type LineRow =
  | { kind: "unchanged" | "added" | "removed"; text: string }
  | { kind: "changed"; spans: Span[] };

export function markdownSpanComparer(cells = maxAlignmentCells) {
  const budget = { remaining: cells };
  return (before: string, after: string) =>
    wordDiff(before, after, budget, markdownWords);
}

function textLines(text: string) {
  const lines = text.replace(/\r\n?/gu, "\n").split("\n");
  return lines.at(-1) === "" ? lines.slice(0, -1) : lines;
}

/** Compares plain text line by line, reading no Markdown. */
export function diffLines(
  previous: string,
  next: string,
  cells = maxAlignmentCells,
) {
  const budget = { remaining: cells };
  const before = textLines(previous);
  const after = textLines(next);
  const matches = matchingItems(before, after, budget);
  matches.push({ before: before.length, after: after.length });
  const rows: LineRow[] = [];
  let i = 0;
  let j = 0;
  for (const match of matches) {
    while (i < match.before || j < match.after) {
      const left = i < match.before ? before[i++] : undefined;
      const right = j < match.after ? after[j++] : undefined;
      if (left !== undefined && right !== undefined)
        rows.push({ kind: "changed", spans: wordDiff(left, right, budget) });
      else if (left !== undefined) rows.push({ kind: "removed", text: left });
      else if (right !== undefined) rows.push({ kind: "added", text: right });
    }
    const same = before[match.before];
    if (same !== undefined) rows.push({ kind: "unchanged", text: same });
    i = match.before + 1;
    j = match.after + 1;
  }
  return rows;
}

/** Combines disjoint edits and returns undefined when their line ranges overlap. */
export function mergeLines(base: string, latest: string, draft: string) {
  if (draft === base) return latest;
  if (latest === base || latest === draft) return draft;
  const lines = base.split("\n");
  const edits = (text: string) => {
    const next = text.split("\n");
    const matches = matchingItems(lines, next, {
      remaining: maxAlignmentCells,
    });
    matches.push({ before: lines.length, after: next.length });
    let start = 0;
    let offset = 0;
    return matches.flatMap(({ before, after }) => {
      const edit = { start, end: before, lines: next.slice(offset, after) };
      start = before + 1;
      offset = after + 1;
      return edit.start === before && !edit.lines.length ? [] : [edit];
    });
  };
  const changes = [...edits(latest), ...edits(draft)].sort(
    (a, b) => a.start - b.start || a.end - b.end,
  );
  const result: string[][] = [];
  let position = 0;
  let previous: (typeof changes)[number] | undefined;
  for (const change of changes) {
    const { start, end, lines: added } = change;
    if (previous?.start === start && previous.end === end) {
      if (
        previous.lines.length === added.length &&
        previous.lines.every((line, index) => line === added[index])
      )
        continue;
      return undefined;
    }
    if (start < position) return undefined;
    result.push(lines.slice(position, start), added);
    position = end;
    previous = change;
  }
  result.push(lines.slice(position));
  return result.flat().join("\n");
}

export type DiffRow =
  | { kind: "unchanged"; blocks: Block[] }
  | { kind: "changed"; before: Block; after: Block; spans: Span[] }
  | { kind: "added" | "removed"; block: Block };

// Edits to a table's pipes or padding leave every parsed cell the same.
function drawnCells(block: Block) {
  const [parsed] = parseMarkdown(block.source);
  return parsed?.kind === "table"
    ? JSON.stringify([parsed.columns, parsed.rows.map(({ cells }) => cells)])
    : block.source;
}

function visibleBlock(block: Block, other?: Block): Block {
  const marker = (block: Block) =>
    block.kind === "code"
      ? fenceMetadata(block.source).join("\n")
      : block.kind === "table"
        ? block.source.split("\n")[1]
        : (block.kind === "item" ? listItem : heading).exec(block.source)?.[0];
  return sourceSyntax.test(block.source) ||
    // The table parser splits at an escaped pipe too.
    (block.kind === "table" && block.source.includes("\\|")) ||
    !block.text.trim() ||
    (block.kind === "code" &&
      other?.kind !== "code" &&
      hasFenceMetadata(block.source)) ||
    (other?.kind === block.kind &&
      (marker(block) !== marker(other) ||
        block.text === other.text ||
        (block.kind === "table" && drawnCells(block) === drawnCells(other)) ||
        block.text.replace(/\s+/gu, " ").trim() ===
          other.text.replace(/\s+/gu, " ").trim()))
    ? { ...block, kind: "source", text: block.source }
    : block;
}

export function diffMarkdown(
  previous: string,
  next: string,
  cells = maxAlignmentCells,
) {
  const budget = { remaining: cells };
  const before = blocks(previous);
  const after = blocks(next);
  const matches = matchingItems(
    before.map(({ source }) => source),
    after.map(({ source }) => source),
    budget,
  );
  matches.push({ before: before.length, after: after.length });
  const rows: DiffRow[] = [];
  let i = 0;
  let j = 0;

  for (const match of matches) {
    while (i < match.before || j < match.after) {
      const old = i < match.before ? before[i] : undefined;
      const next = j < match.after ? after[j] : undefined;
      const left = old && visibleBlock(old, next);
      const right = next && visibleBlock(next, old);
      if (
        left &&
        right &&
        left.kind === right.kind &&
        left.text !== right.text
      ) {
        rows.push({
          kind: "changed",
          before: left,
          after: right,
          spans: wordDiff(
            left.text,
            right.text,
            budget,
            left.kind === "source"
              ? (text) => text.match(sourceWord) ?? []
              : left.kind === "code" || left.kind === "table"
                ? undefined
                : markdownWords,
          ),
        });
        i++;
        j++;
      } else if (left && (!right || match.before - i >= match.after - j)) {
        rows.push({ kind: "removed", block: left });
        i++;
      } else if (right) {
        rows.push({ kind: "added", block: right });
        j++;
      }
    }

    const same = before[match.before];
    if (same) {
      const previous = rows.at(-1);
      if (previous?.kind === "unchanged") previous.blocks.push(same);
      else rows.push({ kind: "unchanged", blocks: [same] });
    }
    i = match.before + 1;
    j = match.after + 1;
  }
  if (previous !== next && rows.every((row) => row.kind === "unchanged"))
    return (
      [
        ["removed", previous],
        ["added", next],
      ] as const
    ).map(([kind, source]): DiffRow => ({
      kind,
      block: { kind: "source", source, text: source, lines: 1 },
    }));
  return rows;
}
