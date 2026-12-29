import type { AgeHistogramCounts } from "@lorebay/ui/age-histogram";
import type { Translate } from "@lorebay/ui/messages";
import type {
  KnowledgeFlag,
  KnowledgeFlagCode,
  KnowledgeHealth,
  KnowledgeHealthCounts,
} from "../../../../api/knowledge";
import { routePath } from "../../../../routes";
import {
  allowedRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { displayCalendarDate } from "../library/model";

export const coreHealthFlags = [
  { id: "change_waiting", tone: "info" },
  { id: "broken_link", tone: "warning" },
  { id: "review_date_passed", tone: "neutral" },
] as const;

export const driftHealthFlags = [
  { id: "changed_since_marked_up_to_date", tone: "neutral" },
  { id: "orphaned", tone: "neutral" },
  { id: "unused", tone: "neutral" },
] as const;

export const allHealthFlags = [...coreHealthFlags, ...driftHealthFlags] as const;

export type HealthFlagTone = "info" | "warning" | "neutral";

export type HealthWaits = {
  total: number;
  oldestMinutes: number;
  counts: AgeHistogramCounts;
};

export type HealthMarkTarget = {
  id: string;
  version: number;
};

export type HealthMarkOutcome = {
  kind: "done" | "partly_done" | "refused" | "failed" | "unknown";
  message: string;
  clearedIds: readonly string[];
  staleIds: readonly string[];
};

export function healthFlagTone(code: string): HealthFlagTone {
  return allHealthFlags.find(({ id }) => id === code)?.tone ?? "neutral";
}

export function isBulkMarkableFlag(flag?: string): boolean {
  return (
    flag === "review_date_passed" || flag === "changed_since_marked_up_to_date"
  );
}

export function hasHealthDrift(counts: KnowledgeHealthCounts): boolean {
  return counts.changed_since_marked_up_to_date !== undefined;
}

export function visibleDriftFlags(counts: KnowledgeHealthCounts) {
  if (!hasHealthDrift(counts)) return [];
  return driftHealthFlags.flatMap((flag) => {
    const count = counts[flag.id];
    return typeof count === "number" && count > 0
      ? [{ ...flag, count }]
      : [];
  });
}

export function healthFlagReason(
  t: Translate,
  flag: Pick<KnowledgeFlag, "flag" | "count" | "label">,
  locale: string,
  reviewDate?: string | null,
): string {
  switch (flag.flag) {
    case "change_waiting":
      return t("web.library.health.reasonWaiting", {
        count: flag.count ?? 1,
      });
    case "broken_link":
      return t("web.library.health.reasonBroken", {
        count: flag.count ?? 1,
      });
    case "review_date_passed":
      if (reviewDate) {
        return t("web.library.health.reasonReviewDatePassedOn", {
          date: displayCalendarDate(locale, reviewDate),
        });
      }
      return flag.label || t("web.library.health.reasonReviewDatePassed");
    case "changed_since_marked_up_to_date":
      return t("web.library.health.reasonChanged");
    case "orphaned":
      return t("web.library.health.reasonOrphaned");
    case "unused":
      return t("web.library.health.reasonUnused");
    default:
      return flag.label || flag.flag;
  }
}

export function healthFlagLabel(
  t: Translate,
  code: KnowledgeFlagCode,
): string {
  switch (code) {
    case "change_waiting":
      return t("web.library.health.flagChangeWaiting");
    case "broken_link":
      return t("web.library.health.flagBrokenLink");
    case "review_date_passed":
      return t("web.library.health.flagReviewDatePassed");
    case "changed_since_marked_up_to_date":
      return t("web.library.health.flagChanged");
    case "orphaned":
      return t("web.library.health.flagOrphaned");
    case "unused":
      return t("web.library.health.flagUnused");
  }
}

export function folderBarParts(
  t: Translate,
  counts: KnowledgeHealthCounts,
) {
  return allHealthFlags.flatMap(({ id, tone }) => {
    const count = counts[id];
    if (typeof count !== "number" || count <= 0) return [];
    return [
      {
        id,
        label: healthFlagLabel(t, id),
        count,
        tone,
      },
    ];
  });
}

export function totalHealthOccurrences(counts: KnowledgeHealthCounts): number {
  return allHealthFlags.reduce((sum, { id }) => sum + (counts[id] ?? 0), 0);
}

export function knowledgeAddress(
  {
    namespace,
    spaceId,
    spaceSlug,
    navigation,
    webBase,
  }: SceneNavigation & { webBase: string },
  path?: string,
) {
  if (
    !namespace ||
    !spaceId ||
    !spaceSlug ||
    navigation.namespace !== namespace
  )
    return;
  const params = { namespace, space: spaceSlug, ...(path ? { path } : {}) };
  return allowedRouteHref(
    webBase,
    navigation,
    routePath("knowledge", params),
    "knowledge",
    { spaceId, params },
  );
}

export function mergeHealthItems(
  existing: KnowledgeHealth["items"],
  next: KnowledgeHealth["items"],
): KnowledgeHealth["items"] {
  const seen = new Set(existing.map((item) => item.id));
  return [...existing, ...next.filter((item) => !seen.has(item.id))];
}
