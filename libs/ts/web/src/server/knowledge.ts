import { getLocale, getTranslations } from "next-intl/server";
import "server-only";

import { headers } from "next/headers";
import { notFound } from "next/navigation";

import {
  listKnowledge,
  readKnowledge,
  readKnowledgeHistory,
  type KnowledgeEntry,
  type KnowledgeListItem,
  type KnowledgeProvenance,
  type KnowledgeVersionItem,
} from "../api/knowledge";
import { routePath } from "../routes";
import { removedChange } from "../tables/notice-change";
import type { ProvenanceFact } from "@lorebay/ui/byline";
import { formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { Draft } from "../views/spaces/knowledge/editor/entry-draft";
import type { EntryVersion } from "../views/spaces/knowledge/editor/entry-workflow";
import {
  channelArguments,
  type ProvenanceChannel,
} from "../views/spaces/knowledge/library/channel";
import {
  deriveFolderName,
  folderHue,
  levelsAt,
  type Entry,
  type Folder,
} from "../views/spaces/knowledge/library/model";
import { isPageRead } from "./address";
import { call, WebApiError } from "./caller";

type SpaceScope = { namespace: string; space: string };

export interface ResolvedKnowledgeLanding {
  mode: "landing" | "folder";
  root: Folder;
  path: readonly string[];
}

export interface ResolvedKnowledgeEntry {
  mode: "entry";
  root: Folder;
  path: readonly string[];
  entry: Entry;
  key: string;
  version: number | undefined;
  olderVersion?: { viewing: number; latest: number; removal?: string };
  notKeptVersion?: { requested: number; current: number };
  moved?: true;
}

export interface ResolvedKnowledgeHistory {
  mode: "history";
  root: Folder;
  path: readonly string[];
  entry: Entry;
  key: string;
  currentVersion: number | undefined;
  versions: readonly EntryVersion[];
  selected: number;
  hasVersionQuery?: boolean;
  moved?: true;
}

export interface ResolvedKnowledgeRedirect {
  mode: "redirect";
  path: readonly string[];
  history?: boolean;
  movedNotice?: string;
}

export type ResolvedKnowledge =
  ResolvedKnowledgeLanding | ResolvedKnowledgeEntry | ResolvedKnowledgeHistory;

export type ResolvedKnowledgeAddress =
  ResolvedKnowledge | ResolvedKnowledgeRedirect;

export function parseVersionQuery(
  raw: string | string[] | undefined,
): number | undefined {
  if (typeof raw !== "string" || !/^[1-9]\d*$/u.test(raw)) return undefined;
  const parsed = Number(raw);
  return Number.isSafeInteger(parsed) ? parsed : undefined;
}

export async function collectPages<Item>(
  readPage: (
    cursor?: string,
  ) => Promise<{ items: Item[]; next_cursor: string | null }>,
): Promise<Item[]> {
  const items: Item[] = [];
  let cursor: string | undefined;
  do {
    const page = await readPage(cursor);
    items.push(...page.items);
    cursor = page.next_cursor ?? undefined;
  } while (cursor !== undefined);
  return items;
}

function ensureFolderPath(
  root: Folder,
  segments: readonly string[],
  displayName?: string,
): Folder {
  let current = root;
  for (let i = 0; i < segments.length; i++) {
    const segment = segments[i];
    if (!segment) continue;
    const lower = segment.toLowerCase();
    let child = current.folders.find(
      (folder) => folder.id.toLowerCase() === lower,
    );
    const isLeaf = i === segments.length - 1;
    if (!child) {
      child = {
        id: segment,
        slug: segment,
        name: isLeaf && displayName ? displayName : deriveFolderName(segment),
        hue: current === root ? folderHue(segment) : current.hue,
        entries: [],
        folders: [],
      };
      (current.folders as Folder[]).push(child);
    } else if (isLeaf && displayName) {
      child.name = displayName;
    }
    current = child;
  }
  return current;
}

function upsertEntry(folder: Folder, entry: Entry): void {
  const entries = folder.entries as Entry[];
  const slugLower = (entry.slug ?? entry.id).toLowerCase();
  const index = entries.findIndex(
    (item) =>
      item.id === entry.id ||
      (item.slug ?? item.id).toLowerCase() === slugLower,
  );
  if (index >= 0) entries[index] = entry;
  else entries.push(entry);
}

function entryFromListItem(item: KnowledgeListItem): Entry | undefined {
  if (!item.id) return undefined;
  const segments = item.path.split("/").filter(Boolean);
  const slug = segments.at(-1);
  if (!slug) return undefined;
  return {
    id: item.id,
    key: item.key,
    shortLink: item.short_link ?? undefined,
    slug,
    canonicalPath: segments.slice(0, -1),
    name: item.name,
    summary: item.summary ?? "",
    body: "",
    dailyReads: [],
  };
}

export async function readKnowledgeTree(scope: SpaceScope): Promise<Folder> {
  const t = await getTranslations();
  const root: Folder = {
    id: "knowledge",
    slug: "",
    name: t("web.knowledge.name"),
    hue: "rules",
    entries: [],
    folders: [],
  };
  const visited = new Set<string>([""]);
  let frontier: string[] = [""];

  while (frontier.length > 0) {
    const pages = await Promise.all(
      frontier.map((prefix) =>
        collectPages((cursor) =>
          call(listKnowledge, {
            ...scope,
            prefix: prefix || undefined,
            limit: 100,
            cursor,
          }),
        ),
      ),
    );
    const nextFrontier: string[] = [];
    for (const items of pages) {
      for (const item of items) {
        if (!item.id && item.path.endsWith("/")) {
          const prefix = item.path.slice(0, -1);
          const segments = prefix.split("/").filter(Boolean);
          if (!segments.length) continue;
          ensureFolderPath(root, segments, item.name);
          const key = prefix.toLowerCase();
          if (!visited.has(key)) {
            visited.add(key);
            nextFrontier.push(prefix);
          }
        } else {
          const entry = entryFromListItem(item);
          if (!entry) continue;
          const folder = ensureFolderPath(root, entry.canonicalPath ?? []);
          const canonical = canonicalFolderIds(root, entry.canonicalPath ?? []);
          upsertEntry(folder, { ...entry, canonicalPath: canonical });
        }
      }
    }
    frontier = nextFrontier;
  }

  return root;
}

function canonicalFolderIds(
  root: Folder,
  segments: readonly string[],
): string[] {
  const matched: string[] = [];
  let current = root;
  for (const segment of segments) {
    const lower = segment.toLowerCase();
    const child = current.folders.find(
      (folder) => folder.id.toLowerCase() === lower,
    );
    if (!child) break;
    matched.push(child.id);
    current = child;
  }
  return matched;
}

function cloneTree(folder: Folder): Folder {
  return {
    ...folder,
    entries: [...folder.entries],
    folders: folder.folders.map(cloneTree),
  };
}

export function projectEntry(
  t: Translate,
  locale: string,
  entry: KnowledgeEntry,
  timeZone: string,
  scope: SpaceScope,
): Entry {
  const segments = entry.path.split("/").filter(Boolean);
  const slug = segments.at(-1) ?? entry.key;
  const credit = entryCredit(t, locale, entry, timeZone);
  const mark = entry.provenance?.marked_up_to_date;
  return {
    id: entry.id,
    key: entry.key,
    shortLink: entry.short_link ?? undefined,
    version: entry.version ?? undefined,
    slug,
    canonicalPath: segments.slice(0, -1),
    changedAt: entry.provenance?.put_back?.at ?? entry.provenance?.at,
    name: entry.name,
    summary: entry.summary ?? "",
    body: entry.content ?? "",
    rule: entry.rule,
    proposed: entry.state === "proposed",
    changeWaiting: entry.state === "change_waiting",
    linkedFrom: entry.linked_from,
    flags: entry.flags,
    reviewBy: entry.review_date,
    canMark: entry.can_mark,
    agentReads: entry.agent_reads,
    flag: entry.flags?.some(({ flag }) => flag === "broken_link")
      ? "broken-links"
      : entry.flags?.some(({ flag }) => flag === "review_date_passed")
        ? "review-due"
        : undefined,
    brokenLinkCount: entry.flags?.find(({ flag }) => flag === "broken_link")
      ?.count,
    markedUpToDate:
      mark && credit.markedUpToDateBy
        ? {
            by: mark.by.name,
            former: mark.by.former,
            date: credit.markedUpToDateBy.date,
            isoDate: mark.at,
            ownPartyMark: mark.own_party_mark,
            relayedBy: mark.relayed_by
              ? {
                  name: mark.relayed_by.name,
                  harness:
                    mark.relayed_by.vendor?.code ??
                    mark.relayed_by.vendor?.name,
                }
              : undefined,
            notMe: mark.not_me,
          }
        : undefined,
    ...credit,
    dailyReads: [],
    attachments: entryFiles(locale, entry.files, timeZone, scope),
  };
}

export function entryFiles(
  locale: string,
  files: KnowledgeEntry["files"],
  timeZone: string,
  { namespace, space }: SpaceScope,
): Entry["attachments"] {
  if (!files.length) return undefined;
  return files.map((file) => ({
    id: file.id,
    name: file.name,
    href: routePath("file", { namespace, space, path: file.id }),
    by: file.attached_by.name,
    date: formats(locale, timeZone).date(file.attached_at, Date.now()),
  }));
}

/** Who put a version in force: its removal actor, approver, or else whoever wrote it directly. */
export function actedBy({
  removed_by,
  approved_by,
  written_by,
}: KnowledgeProvenance) {
  return removed_by?.name ?? approved_by?.name ?? written_by?.person.name ?? "";
}

function writerFact(
  { person, agent }: NonNullable<KnowledgeProvenance["written_by"]>,
  date: string,
): ProvenanceFact {
  if (!agent) return { name: person.name, former: person.former, date };
  return {
    name: agent.name,
    agent: true,
    harness: agent.vendor?.code ?? agent.vendor?.name,
    forWhom: { name: person.name, former: person.former },
    date,
  };
}

function provenanceChannel({
  channel_code,
  channel_values,
  channel,
}: KnowledgeProvenance): ProvenanceChannel | undefined {
  if (channel_code === null) return undefined;
  return { code: channel_code, values: channel_values, words: channel ?? "" };
}

function approvalNote(t: Translate, provenance: KnowledgeProvenance) {
  const args = channelArguments(provenanceChannel(provenance), {
    capitalizeCustom: true,
  });
  const how =
    args.channel === "none"
      ? undefined
      : t("web.knowledgeServer.channel.note", args);
  const mark = provenance.mark || undefined;
  if (how && mark)
    return t("web.knowledgeServer.channel.noteWithMark", { how, mark });
  return how ?? mark;
}

function entryCredit(
  t: Translate,
  locale: string,
  { provenance, kind }: KnowledgeEntry,
  timeZone: string,
): Pick<
  Entry,
  "approver" | "putBack" | "removed" | "writtenBy" | "markedUpToDateBy"
> {
  if (!provenance) return {};
  const date = formats(locale, timeZone).date(provenance.at, Date.now());
  if (kind === "deletion")
    return { removed: { name: actedBy(provenance), date } };
  const { written_by, approved_by, marked_up_to_date, put_back } = provenance;
  const markNotes = marked_up_to_date
    ? [
        marked_up_to_date.own_party_mark,
        marked_up_to_date.relayed_by
          ? t("web.knowledgeServer.channel.relayedBy", {
              agent: `\u2068${marked_up_to_date.relayed_by.name}\u2069`,
            })
          : undefined,
      ].filter(Boolean)
    : [];
  return {
    writtenBy: written_by ? writerFact(written_by, date) : undefined,
    approver: approved_by
      ? {
          name: approved_by.name,
          former: approved_by.former,
          date,
          note: approvalNote(t, provenance),
          edited: provenance.edited_by
            ? t("web.knowledgeServer.server.editedBy", {
                name: provenance.edited_by.name,
              })
            : undefined,
        }
      : undefined,
    markedUpToDateBy: marked_up_to_date
      ? {
          name: marked_up_to_date.by.name,
          former: marked_up_to_date.by.former,
          date: formats(locale, timeZone).date(
            marked_up_to_date.at,
            Date.now(),
          ),
          note: markNotes.length ? markNotes.join(" · ") : undefined,
        }
      : undefined,
    putBack: put_back
      ? {
          ...(put_back.change === "taken_back"
            ? {
                change: put_back.change,
                version: put_back.version,
                fromVersion: put_back.from_version,
              }
            : { change: put_back.change }),
          name: put_back.by.name,
          former: put_back.by.former,
          date: formats(locale, timeZone).date(put_back.at, Date.now()),
        }
      : undefined,
  };
}

export function mergeEntry(
  root: Folder,
  entry: Entry,
): { root: Folder; entry: Entry } {
  const copy = cloneTree(root);
  const pathSegments = entry.canonicalPath ?? [];
  const folder = ensureFolderPath(copy, pathSegments);
  const canonicalPath = canonicalFolderIds(copy, pathSegments);
  const normalized: Entry = { ...entry, canonicalPath };
  upsertEntry(folder, normalized);
  return { root: copy, entry: normalized };
}

function folderPathAt(
  root: Folder,
  segments: readonly string[],
): string[] | undefined {
  const matched: string[] = [];
  let current = root;
  for (const segment of segments) {
    const lower = segment.toLowerCase();
    const child = current.folders.find(
      (folder) => folder.id.toLowerCase() === lower,
    );
    if (!child) return undefined;
    matched.push(child.id);
    current = child;
  }
  return matched;
}

function draftFromEntry(entry: KnowledgeEntry, folderLabel: string): Draft {
  return {
    folder: folderLabel,
    name: entry.name,
    summary: entry.summary ?? "",
    body: entry.content ?? "",
    rule: entry.rule,
  };
}

export type VersionRead =
  | { status: "ok"; value: KnowledgeEntry }
  | { status: "erased" }
  | { status: "not_found" };

export async function readVersionSafely(
  scope: SpaceScope,
  entryPath: string,
  version: number,
): Promise<VersionRead> {
  try {
    const value = await call(readKnowledge, {
      ...scope,
      entry: entryPath,
      r: version,
    });
    return value.not_kept_notice !== undefined
      ? { status: "erased" }
      : { status: "ok", value };
  } catch (error) {
    if (error instanceof WebApiError && error.code === "not_found.generic") {
      return { status: "not_found" };
    }
    throw error;
  }
}

async function readEntryIfPresent(
  scope: SpaceScope,
  entry: string,
  r?: number,
): Promise<KnowledgeEntry | undefined> {
  try {
    return await call(readKnowledge, {
      ...scope,
      entry,
      ...(r !== undefined ? { r } : {}),
    });
  } catch (error) {
    if (
      error instanceof WebApiError &&
      (error.code === "not_found.generic" || error.code === "validation.failed")
    ) {
      return undefined;
    }
    throw error;
  }
}

function mapHistoryVersion(
  locale: string,
  entryId: string,
  item: KnowledgeVersionItem,
  timeZone: string,
  folderLabel: string,
  reads: ReadonlyMap<number, VersionRead>,
  deletionFallback?: { draft?: Draft; from?: number },
): EntryVersion {
  if (item.erased) {
    return {
      n: item.version,
      person: item.erased.by?.name ?? "",
      date: formats(locale, timeZone).date(item.erased.at, Date.now()),
      kind: "erased",
    };
  }
  const fetched = reads.get(item.version);
  const { at, approved_by, put_back, written_by } = item.provenance;
  const takenBack = item.taken_back
    ? { version: item.taken_back.version, person: item.taken_back.by.name }
    : undefined;
  const mayTakeBack =
    item.not_me?.operation === "not_me_knowledge" &&
    item.not_me.state === "available" &&
    item.not_me.entry.id === entryId &&
    item.not_me.version === item.version;
  const applied = {
    n: item.version,
    person: takenBack
      ? takenBack.person
      : put_back
        ? put_back.by.name
        : actedBy(item.provenance),
    date: formats(locale, timeZone).date(put_back?.at ?? at, Date.now()),
    takenBack,
    mayTakeBack,
  };
  if (fetched?.status === "erased") return { ...applied, kind: "erased" };
  const isDeletion = item.kind === "deletion";
  const isRestored = !isDeletion && put_back?.change === "restored";
  return {
    ...applied,
    draft: isDeletion
      ? deletionFallback?.draft
      : fetched?.status === "ok"
        ? draftFromEntry(fetched.value, folderLabel)
        : undefined,
    from: isDeletion
      ? deletionFallback?.from
      : isRestored
        ? put_back.version
        : undefined,
    writer: written_by
      ? {
          name: written_by.agent?.name ?? written_by.person.name,
          forWhom: written_by.agent ? written_by.person.name : undefined,
          harness:
            written_by.agent?.vendor?.code ?? written_by.agent?.vendor?.name,
        }
      : undefined,
    channel: provenanceChannel(item.provenance),
    kind: isDeletion
      ? "removed"
      : isRestored
        ? "restored"
        : approved_by
          ? "approved"
          : "written",
  };
}

export async function resolveKnowledgeAddress({
  namespace,
  space,
  segments,
  requestedVersion,
  timeZone,
}: {
  namespace: string;
  space: string;
  segments: readonly string[];
  requestedVersion: number | undefined;
  timeZone: string;
}): Promise<ResolvedKnowledgeAddress | undefined> {
  const scope = { namespace, space };
  // A decoded `%2F` would otherwise serve a nested entry at a second address.
  if (
    segments.some(
      (part) => !part || part === "." || part === ".." || part.includes("/"),
    )
  ) {
    notFound();
  }

  const tree = await readKnowledgeTree(scope);
  if (segments.length === 0) {
    return { mode: "landing", root: tree, path: [] };
  }

  const matchedFolder = folderPathAt(tree, segments);
  if (matchedFolder) {
    return { mode: "folder", root: tree, path: matchedFolder };
  }

  try {
    return await resolveEntryAddress(
      scope,
      tree,
      segments,
      requestedVersion,
      timeZone,
    );
  } catch (error) {
    if (error instanceof WebApiError && error.code === "not_found.generic") {
      return undefined;
    }
    throw error;
  }
}

function movedRedirect(
  entry: KnowledgeEntry,
  history = false,
): ResolvedKnowledgeRedirect {
  return {
    mode: "redirect",
    path: entry.path.split("/").filter(Boolean),
    ...(history ? { history: true } : {}),
    movedNotice: entry.moved_notice,
  };
}

/** Answers `undefined` when no entry is at the address. */
async function resolveEntryAddress(
  scope: SpaceScope,
  tree: Folder,
  segments: readonly string[],
  requestedVersion: number | undefined,
  timeZone: string,
): Promise<ResolvedKnowledgeAddress | undefined> {
  const [locale, t] = await Promise.all([getLocale(), getTranslations()]);
  if (segments.length >= 2 && segments.at(-1) === "history") {
    const parentSegments = segments.slice(0, -1);
    const parentFolder = folderPathAt(tree, parentSegments);
    const parentLevel = parentFolder
      ? levelsAt(tree, parentFolder).at(-1)
      : undefined;
    const exactHistoryEntry = parentLevel?.entries.some(
      (item) => (item.slug ?? item.id).toLowerCase() === "history",
    );
    const entryPath = parentSegments.join("/");
    const current = !exactHistoryEntry
      ? await readEntryIfPresent(scope, entryPath)
      : undefined;
    const moved = Boolean(
      current && current.path.toLowerCase() !== entryPath.toLowerCase(),
    );
    if (current && moved && !isPageRead(await headers())) {
      return movedRedirect(current, true);
    }
    if (current) {
      const historyItems = await collectPages((cursor) =>
        call(readKnowledgeHistory, {
          ...scope,
          entry: current.id,
          limit: 100,
          cursor,
        }),
      );

      const sorted = [...historyItems].sort((a, b) => b.version - a.version);
      const chosenItem =
        (requestedVersion !== undefined
          ? sorted.find((item) => item.version === requestedVersion)
          : undefined) ??
        sorted.find((item) => item.version === current.version) ??
        sorted[0];
      const chosenIdx = chosenItem ? sorted.indexOf(chosenItem) : -1;
      const priorItem =
        chosenIdx >= 0
          ? sorted
              .slice(chosenIdx + 1)
              .find((item) => item.kind !== "deletion" && !item.erased)
          : undefined;

      const toFetch = [
        chosenItem?.kind === "content" && !chosenItem.erased
          ? chosenItem.version
          : undefined,
        !chosenItem?.erased ? priorItem?.version : undefined,
      ].filter((version): version is number => version !== undefined);
      const uniqueVersions = [...new Set(toFetch)];
      const readEntries = await Promise.all(
        uniqueVersions.map(
          async (version) =>
            [
              version,
              await readVersionSafely(scope, current.id, version),
            ] as const,
        ),
      );
      const reads = new Map<number, VersionRead>(readEntries);
      if (
        current.version !== null &&
        sorted.some(
          (item) =>
            item.version === current.version &&
            !item.erased &&
            item.kind !== "deletion",
        )
      ) {
        reads.set(current.version, { status: "ok", value: current });
      }

      const { root, entry } = mergeEntry(
        tree,
        projectEntry(t, locale, current, timeZone, scope),
      );
      const path = entry.canonicalPath ?? [];
      const levels = levelsAt(root, path);
      const folderLabel =
        levels
          .slice(1)
          .map((folder) => folder.name)
          .join(" / ") || t("web.knowledge.name");
      const priorRead =
        priorItem !== undefined ? reads.get(priorItem.version) : undefined;
      const chosenDeletionDraft =
        chosenItem?.kind === "deletion"
          ? priorRead?.status === "ok"
            ? draftFromEntry(priorRead.value, folderLabel)
            : draftFromEntry(current, folderLabel)
          : undefined;

      const deletionFallback =
        chosenItem?.kind === "deletion"
          ? { from: priorItem?.version, draft: chosenDeletionDraft }
          : undefined;

      const dateCounts = new Map<string, number>();
      const versionDates = sorted.map((item) => {
        const ts = item.erased
          ? item.erased.at
          : (item.provenance.put_back?.at ?? item.provenance.at);
        const day = formats(locale, timeZone).date(ts, Date.now());
        dateCounts.set(day, (dateCounts.get(day) ?? 0) + 1);
        return { ts, day };
      });
      return {
        mode: "history",
        root,
        path,
        entry,
        key: current.key,
        currentVersion: current.version ?? undefined,
        versions: sorted.map((item, idx) => {
          const mapped = mapHistoryVersion(
            locale,
            current.id,
            item,
            timeZone,
            folderLabel,
            reads,
            item === chosenItem ? deletionFallback : undefined,
          );
          const editor = item.erased ? undefined : item.provenance.edited_by;
          if (editor)
            mapped.editedBy = t("web.knowledgeServer.server.editedBy", {
              name: editor.name,
            });
          const info = versionDates[idx];
          if (info && (dateCounts.get(info.day) ?? 0) > 1) {
            const fmt = formats(locale, timeZone);
            const itemYear = fmt.dateTime(info.ts, { year: "numeric" });
            const nowYear = fmt.dateTime(Date.now(), { year: "numeric" });
            return {
              ...mapped,
              date: fmt.dateTime(info.ts, {
                ...(itemYear !== nowYear ? { year: "numeric" } : {}),
                month: "short",
                day: "numeric",
                hour: "numeric",
                minute: "2-digit",
              }),
            };
          }
          return mapped;
        }),
        selected: chosenItem?.version ?? current.version ?? 1,
        ...(requestedVersion !== undefined ? { hasVersionQuery: true } : {}),
        ...(moved ? { moved: true } : {}),
      };
    }
  }

  const entryPath = segments.join("/");
  if (requestedVersion !== undefined) {
    const [requestedEntry, latestEntry] = await Promise.all([
      call(readKnowledge, { ...scope, entry: entryPath, r: requestedVersion }),
      call(readKnowledge, { ...scope, entry: entryPath }),
    ]);
    const moved = latestEntry.path.toLowerCase() !== entryPath.toLowerCase();
    if (moved && !isPageRead(await headers())) {
      return movedRedirect(latestEntry);
    }
    const viewing = requestedEntry.version ?? undefined;
    const latest = latestEntry.version ?? undefined;
    const removal =
      latestEntry.kind === "deletion" && latestEntry.provenance
        ? removedChange(
            t,
            locale,
            actedBy(latestEntry.provenance),
            latestEntry.provenance.at,
            timeZone,
          ).detail
        : undefined;
    const notKeptVersion =
      requestedEntry.not_kept_notice !== undefined && viewing !== undefined
        ? { requested: requestedVersion, current: viewing }
        : undefined;
    const olderVersion =
      !notKeptVersion &&
      viewing !== undefined &&
      latest !== undefined &&
      viewing !== latest
        ? { viewing, latest, removal }
        : undefined;
    const { root, entry } = mergeEntry(
      tree,
      projectEntry(
        t,
        locale,
        viewing === latest
          ? latestEntry
          : { ...requestedEntry, path: latestEntry.path },
        timeZone,
        scope,
      ),
    );
    return {
      mode: "entry",
      root,
      path: entry.canonicalPath ?? [],
      entry,
      key: latestEntry.key,
      version: notKeptVersion?.current ?? latest,
      olderVersion,
      notKeptVersion,
      ...(moved ? { moved: true } : {}),
    };
  }

  const current = await call(readKnowledge, { ...scope, entry: entryPath });
  const moved = current.path.toLowerCase() !== entryPath.toLowerCase();
  if (moved && !isPageRead(await headers())) {
    return movedRedirect(current);
  }
  const { root, entry } = mergeEntry(
    tree,
    projectEntry(t, locale, current, timeZone, scope),
  );
  return {
    mode: "entry",
    root,
    path: entry.canonicalPath ?? [],
    entry,
    key: current.key,
    version: current.version ?? undefined,
    ...(moved ? { moved: true } : {}),
  };
}
