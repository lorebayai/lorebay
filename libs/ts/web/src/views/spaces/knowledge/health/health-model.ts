import { routePath } from "../../../../routes";
import {
  allowedRouteHref,
  type SceneNavigation,
} from "../../../../shell/route-navigation";
import { elapsedDays } from "../../goals/goal-page/goal-model";
import {
  entriesIn,
  syntheticRulesFolderId,
  type Entry,
  type Folder,
} from "../library/model";

export const healthFlags = [
  {
    id: "waiting",
    label: "Changes waiting",
    singular: "change waiting",
    tone: "info",
  },
  {
    id: "broken",
    label: "Broken links",
    singular: "broken link",
    tone: "warning",
  },
  {
    id: "due",
    label: "Review dates passed",
    filterLabel: "Review date passed",
    singular: "review date passed",
    tone: "neutral",
  },
] as const;

type HealthFlag = (typeof healthFlags)[number]["id"];

export type HealthDrift = {
  role: "owner" | "admin" | "contributor" | "viewer";
  changedSinceMarkedUpToDate: number;
  orphaned: number;
  unused: number;
};

export function healthDriftCounts(drift?: HealthDrift) {
  if (
    !drift ||
    (drift.role !== "owner" &&
      drift.role !== "admin" &&
      drift.role !== "contributor")
  )
    return [];
  return [
    {
      id: "changed",
      label: "Changed since marked up to date",
      count: drift.changedSinceMarkedUpToDate,
    },
    { id: "orphaned", label: "Orphaned", count: drift.orphaned },
    { id: "unused", label: "Unused", count: drift.unused },
  ];
}

function flagCount(
  entry: Entry,
  flag: HealthFlag,
  changesByEntry: Readonly<Record<string, number>>,
  existingIds: ReadonlySet<string>,
  asOf?: string,
) {
  if (entry.removed) return 0;
  if (flag === "waiting") return changesByEntry[entry.id] ?? 0;
  if (entry.proposed) return 0;
  if (flag === "broken") {
    if (!entry.linksTo?.length) return Number(entry.flag === "broken-links");
    return entry.linksTo.filter(
      ({ entryId }) => !entryId || !existingIds.has(entryId),
    ).length;
  }
  return Number(
    entry.reviewBy && asOf
      ? elapsedDays(entry.reviewBy, asOf) > 0
      : entry.flag === "review-due",
  );
}

export function healthCounts(
  entries: readonly Entry[],
  changesByEntry: Readonly<Record<string, number>>,
  existingIds: ReadonlySet<string>,
  asOf?: string,
) {
  return healthFlags.map((flag) => ({
    ...flag,
    count: entries.reduce(
      (count, entry) =>
        count + flagCount(entry, flag.id, changesByEntry, existingIds, asOf),
      0,
    ),
  }));
}

export function folderHealth(
  root: Folder,
  changesByEntry: Readonly<Record<string, number>>,
  existingIds: ReadonlySet<string>,
  asOf?: string,
) {
  const placements = new Map<string, string>();
  for (const folder of root.folders) {
    for (const entry of entriesIn(folder)) {
      const current = placements.get(entry.id);
      if (
        current === undefined ||
        folder.id === syntheticRulesFolderId ||
        (current !== syntheticRulesFolderId &&
          entry.canonicalPath?.[0] === folder.id)
      ) {
        placements.set(entry.id, folder.id);
      }
    }
  }
  const entriesByFolder = new Map<string, Entry[]>();
  for (const entry of entriesIn(root)) {
    const folderId = placements.get(entry.id);
    if (folderId === undefined) continue;
    const entries = entriesByFolder.get(folderId);
    if (entries) entries.push(entry);
    else entriesByFolder.set(folderId, [entry]);
  }
  return root.folders.flatMap((folder) => {
    const entries = entriesByFolder.get(folder.id) ?? [];
    const counts = healthCounts(entries, changesByEntry, existingIds, asOf);
    const total = counts.reduce((sum, { count }) => sum + count, 0);
    return total ? [{ folder, entries, counts, total }] : [];
  });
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
