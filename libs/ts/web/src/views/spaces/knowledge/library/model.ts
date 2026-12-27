import {
  allowedRouteHref,
  type RouteNavigation,
} from "../../../../shell/route-navigation";
import type { CoverHue } from "@lorebay/ui/cover";
import type { ProvenanceActor, ProvenanceFact } from "@lorebay/ui/byline";
import { foldLetters, formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { MarkdownEntryLink } from "@lorebay/ui/markdown-view";
import { elapsedDays } from "../../goals/goal-page/goal-model";

type Hue = CoverHue;

export interface Entry {
  id: string;
  key?: string;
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
  approver?: ProvenanceFact;
  writtenBy?: ProvenanceFact;
  markedUpToDateBy?: ProvenanceFact;
  putBack?: {
    change: "restored" | "taken_back";
    name: string;
    former?: boolean;
    date: string;
  };
  removed?: { name: string; date: string };
  reviewBy?: string;
  attachment?: { name: string; href: string; by: string; date: string };
  dailyReads: readonly number[];
  readsInTasks?: number;
  linkedFrom?: readonly string[];
  brokenLinkCount?: number;
  linksTo?: readonly { name: string; entryId?: string }[];
}

/** Reserved identity containing `/` so no real single-level folder segment can collide. */
export const syntheticRulesFolderId = "view/rules";

export interface Folder {
  id: string;
  slug?: string;
  name: string;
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
  return [space, ...folders.map(deriveFolderName)].join(" / ");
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
          { path: nextPath, label: names.join(" / ") },
          ...options(child, nextPath, names),
        ];
      });
  }
  return [{ path: [], label: root.name }, ...options(root, [], [])];
}

export function entryCount(folder: Folder) {
  return entriesIn(folder).filter(
    ({ proposed, removed }) => !proposed && !removed,
  ).length;
}

export function totalReads(entry: Entry) {
  return entry.dailyReads.reduce((total, value) => total + value, 0);
}

export function entryFlag(
  entry: Entry,
  asOf?: string,
  availableEntries?: ReadonlySet<string>,
) {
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
    if (!activity || entry.proposed) continue;
    if (entryFlag(entry, asOf, availableEntries)) counts.fix += 1;
    if (entry.fresh) counts.new += 1;
  }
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

function matchingSnippet(text: string, term: string) {
  const folded = foldLetters(text);
  const start = folded.indexOf(term);
  if (start < 0) return undefined;
  let rawStart = 0;
  let seen = 0;
  for (const ch of text) {
    if (seen >= start) break;
    seen += foldLetters(ch).length;
    rawStart += ch.length;
  }
  const left = Math.max(0, rawStart - 45);
  const right = Math.min(text.length, rawStart + Math.max(100, term.length));
  return `${left ? "…" : ""}${text.slice(left, right).trim()}${right < text.length ? "…" : ""}`;
}

const isolate = (value: string) => `\u2068${value}\u2069`;

export function searchKnowledge(
  folder: Folder,
  levels: readonly Folder[],
  query: string,
  canSeeProposed: boolean,
  compare: (first: string, second: string) => number,
) {
  if (!query.trim()) return [];
  const term = foldLetters(query).trim();
  if (!term) return [];
  const path = levels.slice(1).map(({ name }) => name);
  function search(
    at: Folder,
    names: readonly string[],
  ): { entry: Entry; place: string; snippet: string; rank: number }[] {
    const placeRaw = names.join(" › ");
    const place = names.map(isolate).join(" › ");
    const own = listedEntries(at, canSeeProposed).flatMap((entry) => {
      if (entry.canonicalPath && folder !== at) return [];
      const pathMatch = foldLetters(
        `${placeRaw} ${entry.name} ${entry.slug ?? entry.id}`,
      ).includes(term);
      const summary = matchingSnippet(entry.summary, term);
      const body = matchingSnippet(entry.body, term);
      if (!pathMatch && !summary && !body) return [];
      return [
        {
          entry,
          place,
          snippet: pathMatch ? entry.summary : (summary ?? body ?? ""),
          rank: pathMatch || summary ? 2 : 1,
        },
      ];
    });
    return [
      ...own,
      ...at.folders.flatMap((child) => search(child, [...names, child.name])),
    ];
  }
  return search(folder, path).sort(
    (a, b) => b.rank - a.rank || compareNames(a.entry, b.entry, compare),
  );
}

export function displayDate(locale: string, date: string) {
  return /^\d{4}-\d{2}-\d{2}/.test(date)
    ? formats(locale, "UTC").monthDay(date)
    : date;
}

export function provenanceFor(t: Translate, locale: string, entry: Entry) {
  const putBack: ProvenanceFact | undefined = entry.putBack
    ? {
        name: entry.putBack.name,
        former: entry.putBack.former,
        date: entry.putBack.date,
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
            date: displayDate(locale, fact.isoDate ?? fact.date),
          },
        ]
      : [],
  );
}

export interface Waiting {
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
