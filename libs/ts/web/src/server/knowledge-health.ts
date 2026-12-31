import "server-only";

import {
  getKnowledgeHealth,
  type KnowledgeHealth,
  type KnowledgeHealthCounts,
  type KnowledgeHealthFolder,
  type KnowledgeHealthItem,
} from "../api/knowledge";
import { call, WebApiError } from "./caller";
import { getConfig } from "./config";

const fiveGroupFlagSet = new Set<string>([
  "broken_link",
  "review_date_passed",
  "changed_since_marked_up_to_date",
  "orphaned",
  "unused",
]);

export type KnowledgeHealthSummary = {
  show: boolean;
  count?: number;
};

export function normalizeHealthFolder(raw?: string): string | undefined {
  if (!raw || raw === "all") return undefined;
  const trimmed = raw.trim().replace(/^\/+|\/+$/g, "");
  return trimmed || undefined;
}

export function fiveGroupItems(
  items: readonly KnowledgeHealthItem[],
): KnowledgeHealthItem[] {
  return items.filter((item) =>
    item.flags.some(({ flag }) => fiveGroupFlagSet.has(flag)),
  );
}

export function countFiveGroupEntries(
  items: readonly KnowledgeHealthItem[],
): number {
  const seen = new Set<string>();
  for (const item of items) {
    if (item.flags.some(({ flag }) => fiveGroupFlagSet.has(flag))) {
      seen.add(item.id);
    }
  }
  return seen.size;
}

function hasFiveGroupCount(counts: KnowledgeHealthCounts): boolean {
  return (
    counts.broken_link +
      counts.review_date_passed +
      (counts.changed_since_marked_up_to_date ?? 0) +
      (counts.orphaned ?? 0) +
      (counts.unused ?? 0) >
    0
  );
}

function topFolderHasFiveGroupCount(
  folders: readonly KnowledgeHealthFolder[],
  folder: string,
): boolean {
  const top = folder.split("/")[0]?.toLowerCase();
  if (!top) return true;
  const match = folders.find((item) => item.path.toLowerCase() === top);
  return match ? hasFiveGroupCount(match.counts) : false;
}

export async function readKnowledgeHealthSummary({
  namespaceId,
  spaceId,
}: {
  namespaceId: string;
  spaceId: string;
}): Promise<KnowledgeHealthSummary> {
  let health: KnowledgeHealth;
  try {
    health = await call(getKnowledgeHealth, {
      namespace: namespaceId,
      space: spaceId,
      limit: 100,
    });
  } catch (error) {
    if (error instanceof WebApiError) return { show: false };
    throw error;
  }
  if (!hasFiveGroupCount(health.counts)) return { show: false };
  if (health.next_cursor !== null) return { show: true };
  const count = countFiveGroupEntries(health.items);
  return { show: count > 0, count };
}

export async function readHealthPageSkippingWaitingOnly({
  namespaceId,
  spaceId,
  folder,
  cursor,
  limit,
  targetEntryId,
}: {
  namespaceId: string;
  spaceId: string;
  folder?: string;
  cursor?: string;
  limit?: number;
  targetEntryId?: string;
}): Promise<KnowledgeHealth> {
  const pageLimit = Math.min(limit ?? getConfig().lists.knowledgeRows, 100);
  const normalizedFolder = normalizeHealthFolder(folder);
  const first = await call(getKnowledgeHealth, {
    namespace: namespaceId,
    space: spaceId,
    folder: normalizedFolder,
    cursor,
    limit: pageLimit,
  });
  if (
    !cursor &&
    (!hasFiveGroupCount(first.counts) ||
      (normalizedFolder &&
        !topFolderHasFiveGroupCount(first.folders, normalizedFolder)))
  ) {
    return { ...first, items: [], next_cursor: null };
  }

  const collected = fiveGroupItems(first.items);
  let nextCursor = first.next_cursor;
  const seenCursors = new Set<string>(cursor ? [cursor] : []);

  while (
    nextCursor !== null &&
    !seenCursors.has(nextCursor) &&
    (collected.length === 0 ||
      (targetEntryId !== undefined &&
        !collected.some((item) => item.id === targetEntryId)))
  ) {
    seenCursors.add(nextCursor);
    const next = await call(getKnowledgeHealth, {
      namespace: namespaceId,
      space: spaceId,
      folder: normalizedFolder,
      cursor: nextCursor,
      limit: pageLimit,
    });
    collected.push(...fiveGroupItems(next.items));
    nextCursor = next.next_cursor;
  }

  return {
    ...first,
    items: collected,
    next_cursor: nextCursor,
  };
}
