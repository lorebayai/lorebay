import { foldLetters } from "@lorebay/ui/format";

import type { KnowledgeSearchHit } from "../api/knowledge-search";
import {
  listedEntries,
  type Folder,
} from "../views/spaces/knowledge/library/model";

/** Stands in for the server's search over a sample tree. */
export function searchSample(
  folder: Folder,
  levels: readonly Folder[],
  query: string,
  canSeeProposed: boolean,
): KnowledgeSearchHit[] {
  const words = foldLetters(query).split(/\s+/u).filter(Boolean);
  if (!words.length) return [];
  function search(
    at: Folder,
    segments: readonly string[],
  ): (KnowledgeSearchHit & { rank: number })[] {
    const own = listedEntries(at, canSeeProposed).flatMap((entry) => {
      if (entry.canonicalPath && folder !== at) return [];
      const path = [
        ...(entry.canonicalPath ?? segments),
        entry.slug ?? entry.id,
      ].join("/");
      const near = foldLetters(`${path}\n${entry.name}\n${entry.summary}`);
      const all = `${near}\n${foldLetters(entry.body)}`;
      if (!words.every((word) => all.includes(word))) return [];
      const missing = words.find((word) => !near.includes(word));
      const line = entry.body
        .split("\n")
        .find((line) => missing && foldLetters(line).includes(missing));
      return [
        {
          id: entry.id,
          path,
          name: entry.name,
          text: line ?? entry.summary,
          rank: words.some((word) => near.includes(word)) ? 0 : 1,
        },
      ];
    });
    return [
      ...own,
      ...at.folders.flatMap((child) => search(child, [...segments, child.id])),
    ];
  }
  return search(
    folder,
    levels.slice(1).map(({ id }) => id),
  ).sort((a, b) => a.rank - b.rank || a.path.localeCompare(b.path));
}
