import {
  allowedRouteHref,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type { KnowledgeFlag } from "../../../../api/knowledge";
import type { NotMe } from "../../../../api/requests";
import type { CoverHue } from "@lorebay/ui/cover";
import type { ProvenanceActor, ProvenanceFact } from "@lorebay/ui/byline";
import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { MarkdownEntryLink } from "@lorebay/ui/markdown-view";
import { elapsedDays } from "../../goals/goal-page/goal-model";

type Hue = CoverHue;

export interface MarkedUpToDateMeta {
  by: string;
  former?: boolean;
  date: string;
  isoDate?: string;
  ownPartyMark?: string;
  relayedBy?: { name: string; harness?: string };
  notMe?: NotMe;
}

export interface Entry {
  id: string;
  key?: string;
  shortLink?: string;
  version?: number;
  slug?: string;
  changedAt?: string;
  canonicalPath?: readonly string[];
  name: string;
  summary: string;
  body: string;
  rule?: boolean;
  proposed?: boolean;
  waitingChanges?: number;
  changeWaiting?: boolean;
  fresh?: boolean;
  flag?: "review-due" | "broken-links";
  flags?: readonly KnowledgeFlag[];
  canMark?: boolean;
  agentReads?: { reads: number; tasks: number; days: number };
  approver?: ProvenanceFact;
  writtenBy?: ProvenanceFact;
  markedUpToDateBy?: ProvenanceFact;
  markedUpToDate?: MarkedUpToDateMeta;
  putBack?: (
    | { change: "restored" }
    | { change: "taken_back"; version: number; fromVersion: number }
  ) & {
    name: string;
    former?: boolean;
    date: string;
  };
  removed?: { name: string; date: string };
  reviewBy?: string;
  attachments?: readonly {
    id?: string;
    name: string;
    href: string;
    by: string;
    date: string;
  }[];
  dailyReads: readonly number[];
  readsInTasks?: number;
  linkedFrom?: readonly string[];
  brokenLinkCount?: number;
  linksTo?: readonly { name: string; entryId?: string }[];
}

export function availableMarkNotMe(
  entry?: Pick<Entry, "id" | "markedUpToDate">,
): string | undefined {
  const notMe = entry?.markedUpToDate?.notMe;
  if (
    !entry ||
    !notMe ||
    notMe.state !== "available" ||
    notMe.operation !== "not_me_knowledge" ||
    notMe.entry.id !== entry.id ||
    typeof notMe.mark !== "string" ||
    notMe.mark.length === 0
  ) {
    return undefined;
  }
  return notMe.mark;
}

/** Reserved identity containing `/` so no real single-level folder segment can collide. */
export const syntheticRulesFolderId = "view/rules";

export interface Folder {
  id: string;
  slug?: string;
  name: string;
  reviewCount?: number;
  hue: Hue;
  entries: readonly Entry[];
  folders: readonly Folder[];
}

export type KnowledgeOrder = "name" | "recent" | "reads" | "attention";

export interface Location {
  path: readonly string[];
  entryId?: string;
  trail?: readonly string[];
  order?: KnowledgeOrder;
  /** The entry's own address, when the loaded tree doesn't give it. */
  entryHref?: string;
}

export function listedEntries(folder: Folder, canSeeProposed: boolean) {
  return folder.entries.filter(
    (entry) => !entry.removed && (!entry.proposed || canSeeProposed),
  );
}

export function knowledgeBacklinks(
  entry: Entry,
  entries: readonly Entry[],
  compare: (first: string, second: string) => number,
) {
  const linkedFrom = new Set(entry.linkedFrom);
  return entries
    .filter(
      (item) =>
        item.id !== entry.id &&
        !item.removed &&
        !item.proposed &&
        (linkedFrom.has(item.id) ||
          item.linksTo?.some(({ entryId }) => entryId === entry.id)),
    )
    .sort((a, b) => compareNames(a, b, compare));
}

export function entriesIn(folder: Folder): Entry[] {
  const byId = new Map<string, Entry>();
  for (const entry of [
    ...folder.entries,
    ...folder.folders.flatMap(entriesIn),
  ]) {
    if (!byId.has(entry.id) || !entry.canonicalPath) byId.set(entry.id, entry);
  }
  return [...byId.values()];
}

export function levelsAt(root: Folder, path: readonly string[]) {
  const levels = [root];
  for (const id of path) {
    const next = levels.at(-1)?.folders.find((child) => child.id === id);
    if (!next) break;
    levels.push(next);
  }
  return levels;
}

const folderHues: readonly CoverHue[] = [
  "brand",
  "customers",
  "launch",
  "pricing",
  "support",
  "sales",
  "dispatch",
  "contracts",
];

const hueSet = new Set<string>(folderHues);

export function folderHue(segment: string): CoverHue {
  const lower = segment.toLowerCase();
  if (hueSet.has(lower)) return lower as CoverHue;
  let hash = 0;
  for (let i = 0; i < lower.length; i++) {
    hash = (hash * 31 + lower.charCodeAt(i)) >>> 0;
  }
  return folderHues[hash % folderHues.length] ?? "brand";
}

export function deriveFolderName(segment: string): string {
  const words = segment.replace(/[-_]+/g, " ");
  return words ? words.charAt(0).toUpperCase() + words.slice(1) : segment;
}

export function entryPlace(space: string, path: string): string {
  const folders = path.split("/").slice(0, -1);
  return [space, ...folders.map(deriveFolderName)].filter(Boolean).join(" / ");
}

export function folderPathLabel(
  root: Folder | undefined,
  segments: readonly string[],
  rootName: string,
): string {
  const names: string[] = [];
  let current: Folder | undefined = root;
  for (const segment of segments) {
    const lower = segment.toLowerCase();
    const match: Folder | undefined = current?.folders.find(
      (child) => child.id === segment || child.id.toLowerCase() === lower,
    );
    names.push(match?.name ?? deriveFolderName(segment));
    current = match;
  }
  return names.join(" / ") || rootName;
}

export function entryAddress(
  root: Folder,
  id: string,
  path: readonly string[] = [],
): Location | undefined {
  const entry = root.entries.find((item) => item.id === id);
  if (entry) return { path: entry.canonicalPath ?? path, entryId: id };
  for (const folder of root.folders) {
    const found = entryAddress(folder, id, [...path, folder.id]);
    if (found) return found;
  }
}

function knowledgeSegments(levels: readonly Folder[], entry?: Entry) {
  const segments = levels.slice(1).map(({ slug, id }) => slug ?? id);
  if (entry) segments.push(entry.slug ?? entry.id);
  return segments;
}

export function knowledgeHref(
  base: string,
  levels: readonly Folder[],
  entry?: Entry,
) {
  const segments = knowledgeSegments(levels, entry);
  return [base.replace(/\/$/, ""), ...segments.map(encodeURIComponent)].join(
    "/",
  );
}

export function knowledgeLinks(
  root: Folder,
  base: string,
  entries: readonly Entry[] = entriesIn(root),
  destination?: { base: string; navigation: RouteNavigation },
) {
  const paths = new Map<string, MarkdownEntryLink>();
  const keys = new Map<string, MarkdownEntryLink>();
  const ids = new Map<string, MarkdownEntryLink>();
  const lastSegments = new Map<string, MarkdownEntryLink | undefined>();
  const addresses = entries.flatMap((entry) => {
    if (entry.removed || entry.proposed) return [];
    const address = entryAddress(root, entry.id);
    if (!address) return [];
    const levels = levelsAt(root, address.path);
    const authored = knowledgeHref(base, levels, entry);
    const href = destination
      ? allowedRouteHref(
          destination.base,
          destination.navigation,
          authored,
          "knowledge",
        )
      : authored;
    if (!href) return [];
    const folders = levels.length > 1 ? levels.slice(1) : levels;
    const title = [...folders.map(({ name }) => name), entry.name].join(" › ");
    const link = {
      href: new URL(href, "https://lorebay.example.com").pathname,
      title,
    };
    paths.set(knowledgeSegments(levels, entry).join("/").toLowerCase(), link);
    if (entry.key) keys.set(entry.key.toLowerCase(), link);
    ids.set(entry.id.toLowerCase(), link);
    const last = (entry.slug ?? entry.id).toLowerCase();
    lastSegments.set(last, lastSegments.has(last) ? undefined : link);
    return [{ entry, href, title }];
  });
  const markdown = Object.fromEntries([
    ...[...lastSegments].flatMap(([last, link]) =>
      link ? [[last, link] as const] : [],
    ),
    ...ids,
    ...keys,
    ...paths,
  ]);
  return { addresses, markdown };
}

export interface KnowledgeFolderOption {
  path: readonly string[];
  label: string;
  name?: string;
}

export function knowledgeFolderOptions(
  root: Folder,
  compare: (first: string, second: string) => number,
): KnowledgeFolderOption[] {
  function options(
    folder: Folder,
    path: readonly string[],
    ancestors: readonly string[],
  ): KnowledgeFolderOption[] {
    return folder.folders
      .filter(({ id }) => path.length > 0 || id !== syntheticRulesFolderId)
      .toSorted((a, b) => compareNames(a, b, compare))
      .flatMap((child) => {
        const nextPath = [...path, child.id];
        const names = [...ancestors, child.name];
        return [
          { path: nextPath, label: names.join(" / "), name: child.name },
          ...options(child, nextPath, names),
        ];
      });
  }
  return [
    { path: [], label: root.name, name: root.name },
    ...options(root, [], []),
  ];
}

export function entryCount(folder: Folder) {
  return entriesIn(folder).filter(
    ({ proposed, removed }) => !proposed && !removed,
  ).length;
}

export function totalReads(entry: Entry) {
  return (
    entry.agentReads?.reads ??
    entry.dailyReads.reduce((total, value) => total + value, 0)
  );
}

export function entryFlag(
  entry: Entry,
  asOf?: string,
  availableEntries?: ReadonlySet<string>,
) {
  if (entry.flags !== undefined) {
    if (entry.flags.some(({ flag }) => flag === "broken_link"))
      return "broken-links";
    if (entry.flags.some(({ flag }) => flag === "review_date_passed"))
      return "review-due";
    return undefined;
  }
  if (
    entry.linksTo?.length &&
    entry.linksTo.some(
      ({ entryId }) =>
        !entryId || (availableEntries && !availableEntries.has(entryId)),
    )
  ) {
    return "broken-links";
  }
  if (entry.reviewBy && asOf && elapsedDays(entry.reviewBy, asOf) > 0) {
    return "review-due";
  }
  return entry.flag === "review-due" && entry.reviewBy && asOf
    ? undefined
    : entry.flag;
}

export function countsFor(
  item: Folder | Entry,
  canReview: boolean,
  activity: boolean,
  asOf?: string,
  availableEntries?: ReadonlySet<string>,
) {
  const counts = { review: 0, fix: 0, new: 0 };
  for (const entry of "folders" in item ? entriesIn(item) : [item]) {
    if (entry.removed) continue;
    if (canReview)
      counts.review += entry.waitingChanges ?? Number(Boolean(entry.proposed));
    if (entry.proposed) continue;
    if (entryFlag(entry, asOf, availableEntries)) counts.fix += 1;
    if (activity && entry.fresh) counts.new += 1;
  }
  if (canReview && "folders" in item && item.reviewCount !== undefined)
    counts.review = item.reviewCount;
  return counts;
}

export function compareNames(
  a: { name: string },
  b: { name: string },
  compare: (first: string, second: string) => number,
) {
  return compare(a.name, b.name);
}

export function folderNumbers(folder: Folder) {
  const entries = entriesIn(folder).filter(
    ({ proposed, removed }) => !proposed && !removed,
  );
  return {
    entries: entries.length,
    fresh: entries.filter(({ fresh }) => fresh).length,
    daily: Array.from({ length: 14 }, (_, day) =>
      entries.reduce((sum, entry) => sum + (entry.dailyReads[day] ?? 0), 0),
    ),
  };
}

export function mostRead(
  entries: readonly Entry[],
  compare: (first: string, second: string) => number,
) {
  return entries
    .filter(({ removed, proposed }) => !removed && !proposed)
    .map((entry) => ({ entry, count: totalReads(entry) }))
    .filter(({ count }) => count > 0)
    .sort(
      (a, b) => b.count - a.count || compareNames(a.entry, b.entry, compare),
    )
    .slice(0, 5);
}

export function displayDate(locale: string, date: string) {
  return /^\d{4}-\d{2}-\d{2}/.test(date)
    ? formats(locale, "UTC").monthDay(date)
    : date;
}

/** Formats a calendar-only YYYY-MM-DD date in the interface locale, including year when requested or outside the current year. */
export function displayCalendarDate(
  locale: string,
  iso: string,
  alwaysYear = false,
) {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(iso);
  if (!match) return iso;
  const year = Number(match[1]);
  const formatted = formats(locale, "UTC");
  return alwaysYear || year !== new Date().getUTCFullYear()
    ? formatted.dateTime(iso, {
        month: "short",
        day: "numeric",
        year: "numeric",
      })
    : formatted.monthDay(iso);
}

export function provenanceFor(
  t: Translate,
  locale: string,
  entry: Entry,
  putBackWords?: string,
) {
  const putBack: ProvenanceFact | undefined = entry.putBack
    ? {
        name: entry.putBack.name,
        former: entry.putBack.former,
        date: entry.putBack.date,
        note: entry.putBack.change === "taken_back" ? putBackWords : undefined,
      }
    : undefined;
  const entries = [
    [t("web.library.provenance.writtenBy"), entry.writtenBy],
    [t("web.library.provenance.approvedBy"), entry.approver],
    [t("web.library.provenance.markedUpToDateBy"), entry.markedUpToDateBy],
    [
      entry.putBack?.change === "taken_back"
        ? t("web.library.provenance.takenBackBy")
        : t("web.library.provenance.restoredBy"),
      putBack,
    ],
  ] as const;
  return entries.flatMap(([label, fact]) =>
    fact
      ? [
          {
            ...fact,
            label,
            date: fact.date
              ? displayDate(locale, fact.date)
              : fact.isoDate
                ? displayDate(locale, fact.isoDate)
                : "",
          },
        ]
      : [],
  );
}

export interface Waiting {
  request?: string;
  /** Who asked every change counted; unset when several did. */
  actor?: string;
  bareName?: string;
  /** Set for an agent, whose tool may not be known. */
  agent?: boolean;
  harness?: string;
  /** "also" when the reader may decide what waits on someone else. */
  group: "you" | "also";
  /** Proposed changes left to decide. */
  count: number;
  /** The entry's name, when one change is left. */
  entry?: string;
  age: string;
  /** The one person every change counted waits on. */
  waitsOn?: string;
  forWhom?: ProvenanceActor;
}
