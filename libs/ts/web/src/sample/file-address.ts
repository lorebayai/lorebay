import { fileSelection } from "../api/files";
import { diffLines } from "@lorebay/ui/diff-view";
import { routePath } from "../routes";
import { world } from "@lorebay/ui/story-data";

export function sampleFileAddress({
  space,
  directory,
  name,
}: (typeof world.files)[number]) {
  return routePath("file", {
    namespace: world.org.slug,
    space,
    path: `${directory}/${name}`,
  });
}

import type {
  FileAddress,
  FileCopy,
  FileViewRecord,
} from "../views/spaces/files/file-view/file-record";

export function sampleFileComparison(
  file: FileViewRecord,
  pair: FileAddress["compare"],
): FileViewRecord {
  if (!pair) return file;
  const [from, to] = pair;
  const comparison = file.comparison;
  if (
    comparison?.sides[0]?.number === from &&
    comparison.sides[1]?.number === to
  )
    return file;
  if (
    comparison?.sides[0]?.number === to &&
    comparison.sides[1]?.number === from
  ) {
    return {
      ...file,
      comparison: {
        ...comparison,
        sides: [...comparison.sides].reverse(),
        difference:
          comparison.difference?.replace(/^[+-](?= )/gmu, (mark) =>
            mark === "+" ? "-" : "+",
          ) ?? null,
      },
    };
  }
  const before = file.versions.find(({ number }) => number === from)?.source;
  const after = file.versions.find(({ number }) => number === to)?.source;
  if (before === undefined || after === undefined) return file;
  const difference = diffLines(before, after)
    .map((row) => {
      if (row.kind !== "changed")
        return `${row.kind === "removed" ? "-" : row.kind === "added" ? "+" : " "} ${row.text}\n`;
      const left = row.spans
        .map((span) => ("same" in span ? span.same : span.removed))
        .join("");
      const right = row.spans
        .map((span) => ("same" in span ? span.same : span.added))
        .join("");
      return `- ${left}\n+ ${right}\n`;
    })
    .join("");
  return {
    ...file,
    comparison: { difference, sides: [{ number: from }, { number: to }] },
  };
}

export function resolveFileSelection(
  query: URLSearchParams,
  versions: readonly Pick<FileCopy, "number" | "deleted">[],
): Omit<FileAddress, "record"> | undefined {
  const selection = fileSelection(query);
  if (!selection) return;
  if (selection.compare) {
    const [from, to] = selection.compare.split("..");
    const first = Number(from);
    const last = Number(to);
    if (
      [first, last].every((number) =>
        versions.some((copy) => copy.number === number),
      )
    )
      return { compare: [first, last] };
    return;
  }
  if (!selection.v) return {};
  const version = Number(selection.v);
  if (versions.some((copy) => copy.number === version)) return { version };
}
