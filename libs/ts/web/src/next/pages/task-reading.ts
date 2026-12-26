import type { Translate } from "@lorebay/ui/messages";
import { parseMarkdown } from "@lorebay/ui/markdown-view";
import type {
  Block,
  Doc,
  ReadingNote,
  ReadingPlace,
  ReviewReading,
} from "@lorebay/ui/result-reader";

import type { TaskResult } from "../../api/tasks";

interface ReadingFile {
  id: string;
  version: number;
}

type ResultDeliverable = TaskResult["deliverables"][number];
type DeliverableFile = Extract<ResultDeliverable, { id: string }>;

const ownTextKinds = new Set(["markdown", "plain_text", "code", "json", "csv"]);
const preformattedKinds = new Set(["code", "json", "csv"]);
const MAX_TEXT_BYTES = 1_000_000;

function isDeliverableFile(item: ResultDeliverable): item is DeliverableFile {
  return !("tombstone" in item) && !item.link;
}

function isOwnText(kind: string) {
  return ownTextKinds.has(kind);
}

export function readingFiles(
  result: Pick<TaskResult, "deliverables" | "open">,
): ReadingFile[] {
  const passageFileIds = new Set(
    result.open.flatMap(({ passage }) => (passage ? [passage.file.id] : [])),
  );
  return result.deliverables.flatMap((item) => {
    if (!isDeliverableFile(item)) return [];
    if (!isOwnText(item.kind)) return [];
    if (item.version === undefined) return [];
    if (item.size === undefined || item.size > MAX_TEXT_BYTES) return [];
    if (item.role !== "requested" && !passageFileIds.has(item.id)) return [];
    return [{ id: item.id, version: item.version }];
  });
}

function markdownBlocks(text: string) {
  const blocks: Block[] = [];
  const starts: number[] = [];
  for (const block of parseMarkdown(text)) {
    const start = block.line + 1;
    starts.push(start);
    const id = `L${String(start)}`;
    switch (block.kind) {
      case "heading":
        blocks.push({ id, kind: "heading", text: block.text });
        break;
      case "paragraph":
      case "quote":
        blocks.push({ id, kind: "text", text: block.text });
        break;
      case "code":
        blocks.push({ id, kind: "text", text: block.text, pre: true });
        break;
      case "bullet-list":
        blocks.push({
          id,
          kind: "list",
          items: block.items.map((item) => item.text),
        });
        break;
      case "ordered-list":
        blocks.push({
          id,
          kind: "list",
          items: block.items.map((item) => item.text),
          ordered: true,
          start: block.start,
        });
        break;
      case "table":
        blocks.push({
          id,
          kind: "table",
          head: block.columns,
          rows: block.rows.map((row) => row.cells),
        });
        break;
    }
  }
  return { blocks, starts };
}

function preformattedBlocks(
  lines: readonly string[],
  passageStarts: readonly number[],
): { blocks: Block[]; starts: number[] } {
  const boundaries = [
    ...new Set(
      [1, ...passageStarts].filter(
        (start) =>
          Number.isInteger(start) &&
          start >= 1 &&
          start <= lines.length &&
          (start === 1 || Boolean(lines[start - 1]?.trim())),
      ),
    ),
  ].sort((a, b) => a - b);
  const blocks: Block[] = [];
  const starts: number[] = [];
  boundaries.forEach((start, index) => {
    const end = boundaries[index + 1] ?? lines.length + 1;
    starts.push(start);
    blocks.push({
      id: `L${String(start)}`,
      kind: "text",
      text: lines.slice(start - 1, end - 1).join("\n"),
      pre: true,
    });
  });
  return { blocks, starts };
}

function plainBlocks(
  file: DeliverableFile,
  text: string,
  passageStarts: readonly number[] = [],
) {
  const lines = text
    .split("\n")
    .map((line) => (line.endsWith("\r") ? line.slice(0, -1) : line));
  const content = lines.join("\n");
  if (!content.trim()) return { blocks: [], starts: [] };
  if (preformattedKinds.has(file.kind))
    return preformattedBlocks(lines, passageStarts);
  const blocks: Block[] = [];
  const starts: number[] = [];
  const literal = file.kind === "plain_text";
  let index = 0;
  while (index < lines.length) {
    if (!lines[index]?.trim()) {
      index++;
      continue;
    }
    const start = index + 1;
    const run: string[] = [];
    while (index < lines.length && lines[index]?.trim()) {
      run.push(lines[index] ?? "");
      index++;
    }
    starts.push(start);
    blocks.push({
      id: `L${String(start)}`,
      kind: "text",
      text: run.join("\n"),
      ...(literal ? { literal: true } : {}),
    });
  }
  return { blocks, starts };
}

export function textDocument(
  file: DeliverableFile,
  text: string,
  passageStarts: readonly number[] = [],
) {
  const normalized = text.replace(/\r(?!\n)/gu, "");
  const { blocks, starts } =
    file.kind === "markdown"
      ? markdownBlocks(normalized)
      : plainBlocks(file, normalized, passageStarts);
  const doc: Doc = {
    id: file.id,
    name: file.title,
    title: file.title,
    pages: [blocks],
    singleVersion: true,
  };
  return { doc, starts };
}

export function projectReading({
  t,
  result,
  texts,
  agent,
  harness,
}: {
  t: Translate;
  result: TaskResult;
  texts: ReadonlyMap<string, string>;
  agent: string;
  harness?: string;
}): {
  documents: Doc[];
  reading?: ReviewReading;
  placed: ReadonlySet<number>;
} {
  const files = new Map(
    result.deliverables
      .filter(isDeliverableFile)
      .map((file) => [file.id, file]),
  );
  const documents: Doc[] = [];
  const loaded = new Map<
    string,
    {
      doc: Doc;
      starts: number[];
      version: number;
      order: number;
      pre: boolean;
    }
  >();
  for (const readingFile of readingFiles(result)) {
    const file = files.get(readingFile.id);
    const text = texts.get(`${readingFile.id}:${String(readingFile.version)}`);
    if (!file || text === undefined) continue;
    const passageStarts = result.open.flatMap(({ kind, passage }) =>
      kind === "note" &&
      passage &&
      passage.file.id === readingFile.id &&
      passage.version === readingFile.version
        ? [passage.lines.start]
        : [],
    );
    const { doc, starts } = textDocument(file, text, passageStarts);
    if ((doc.pages[0]?.length ?? 0) === 0) continue;
    documents.push(doc);
    loaded.set(file.id, {
      doc,
      starts,
      version: readingFile.version,
      order: documents.length - 1,
      pre: preformattedKinds.has(file.kind),
    });
  }

  const places: {
    fileId: string;
    blockId: string;
    fileOrder: number;
    blockOrder: number;
    notes: ReadingNote[];
  }[] = [];
  const byBlock = new Map<string, (typeof places)[number]>();
  const placed = new Set<number>();
  result.open.forEach((note, index) => {
    const passage = note.passage;
    if (!passage || note.kind !== "note") return;
    const file = loaded.get(passage.file.id);
    if (!file || file.version !== passage.version) return;
    const blocks = file.doc.pages[0] ?? [];
    let blockIndex = -1;
    for (let position = 0; position < file.starts.length; position++) {
      const start = file.starts[position];
      if (start !== undefined && start <= passage.lines.start) {
        blockIndex = position;
      }
    }
    if (blockIndex < 0) blockIndex = 0;
    const block = blocks[blockIndex];
    if (!block) return;
    const key = `${passage.file.id}\u0000${block.id}`;
    const readingNote: ReadingNote = {
      author: agent,
      harness,
      label: t("web.tasks.taskPage.asksLabel", { agent }),
      quote: passage.quote,
      quotePre: file.pre,
      words: note.text,
    };
    let place = byBlock.get(key);
    if (!place) {
      place = {
        fileId: passage.file.id,
        blockId: block.id,
        fileOrder: file.order,
        blockOrder: blockIndex,
        notes: [],
      };
      byBlock.set(key, place);
      places.push(place);
    }
    place.notes.push(readingNote);
    placed.add(index);
  });

  places.sort(
    (a, b) => a.fileOrder - b.fileOrder || a.blockOrder - b.blockOrder,
  );
  const readingPlaces: ReadingPlace[] = places.map(
    ({ fileId, blockId, notes }) => ({ fileId, blockId, notes }),
  );
  return {
    documents,
    reading: readingPlaces[0]
      ? { fileId: readingPlaces[0].fileId, places: readingPlaces }
      : undefined,
    placed,
  };
}
