import "server-only";

import type { AgeHistogramCounts } from "@lorebay/ui/age-histogram";
import {
  getKnowledgeHealth,
  knowledgeFlagCodes,
  type KnowledgeFlagCode,
  type KnowledgeHealth,
} from "../api/knowledge";
import { call } from "./caller";
import { getConfig } from "./config";

const coreFlags = new Set<string>([
  "change_waiting",
  "broken_link",
  "review_date_passed",
]);
const flagCodeSet = new Set<string>(knowledgeFlagCodes);

export function normalizeHealthFlag(
  raw?: string,
): KnowledgeFlagCode | undefined {
  if (!raw || raw === "all") return undefined;
  return flagCodeSet.has(raw) ? (raw as KnowledgeFlagCode) : undefined;
}

export function normalizeHealthFolder(raw?: string): string | undefined {
  if (!raw || raw === "all") return undefined;
  const trimmed = raw.trim().replace(/^\/+|\/+$/g, "");
  return trimmed || undefined;
}

export function isDriftFlag(flag?: string): boolean {
  return Boolean(flag && flagCodeSet.has(flag) && !coreFlags.has(flag));
}

export function hasDriftCounts(
  counts: Pick<KnowledgeHealth["counts"], "changed_since_marked_up_to_date">,
): boolean {
  return counts.changed_since_marked_up_to_date !== undefined;
}

const bucketByLabel = new Map<string, keyof AgeHistogramCounts>([
  ["today", "today"],
  ["1\u20133 d", "oneToThreeDays"],
  ["4\u20137 d", "fourToSevenDays"],
  ["older", "older"],
]);

export type HealthWaitsView = {
  total: number;
  oldestMinutes: number;
  counts: AgeHistogramCounts;
};

export type KnowledgeHealthViewData = {
  health: KnowledgeHealth;
  activeFlag?: KnowledgeFlagCode;
  activeFolder?: string;
  waits: HealthWaitsView;
};

export type KnowledgeHealthSummary = {
  flagged: number;
  entries: number;
  waitsTotal: number;
};

export function toWaitsView(
  waits: KnowledgeHealth["waits"],
  nowMs: number,
): HealthWaitsView {
  const counts: AgeHistogramCounts = {
    today: 0,
    oneToThreeDays: 0,
    fourToSevenDays: 0,
    older: 0,
  };
  for (const bucket of waits.buckets) {
    const key = bucketByLabel.get(bucket.label);
    if (key) counts[key] += bucket.count;
  }
  const oldestMs = waits.oldest_at ? Date.parse(waits.oldest_at) : Number.NaN;
  const oldestMinutes = Number.isFinite(oldestMs)
    ? Math.max(0, Math.floor((nowMs - oldestMs) / 60_000))
    : 0;
  return { total: waits.total, oldestMinutes, counts };
}

export async function readKnowledgeHealthData({
  namespaceId,
  spaceId,
  flag,
  folder,
  cursor,
  limit,
}: {
  namespaceId: string;
  spaceId: string;
  flag?: string;
  folder?: string;
  cursor?: string;
  limit?: number;
}): Promise<KnowledgeHealthViewData> {
  const pageLimit = limit ?? getConfig().lists.knowledgeRows;
  const normalizedFlag = normalizeHealthFlag(flag);
  const normalizedFolder = normalizeHealthFolder(folder);
  const first = await call(getKnowledgeHealth, {
    namespace: namespaceId,
    space: spaceId,
    flag: normalizedFlag,
    folder: normalizedFolder,
    cursor,
    limit: pageLimit,
  });
  const nowMs = Date.now();
  if (
    !cursor &&
    normalizedFlag &&
    isDriftFlag(normalizedFlag) &&
    !hasDriftCounts(first.counts)
  ) {
    const fallback = await call(getKnowledgeHealth, {
      namespace: namespaceId,
      space: spaceId,
      folder: normalizedFolder,
      limit: pageLimit,
    });
    return {
      health: fallback,
      activeFlag: undefined,
      activeFolder: normalizedFolder,
      waits: toWaitsView(fallback.waits, Date.now()),
    };
  }
  return {
    health: first,
    activeFlag: normalizedFlag,
    activeFolder: normalizedFolder,
    waits: toWaitsView(first.waits, nowMs),
  };
}

export async function readKnowledgeHealthSummary({
  namespaceId,
  spaceId,
}: {
  namespaceId: string;
  spaceId: string;
}): Promise<KnowledgeHealthSummary> {
  const health = await call(getKnowledgeHealth, {
    namespace: namespaceId,
    space: spaceId,
    limit: 1,
  });
  return {
    flagged: health.flagged,
    entries: health.entries,
    waitsTotal: health.waits.total,
  };
}
