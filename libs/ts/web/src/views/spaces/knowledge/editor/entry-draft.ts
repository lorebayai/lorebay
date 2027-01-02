import type { DatePickerProps } from "@lorebay/ui/date-picker";
import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import { viewStateKey } from "../../../../shell/route-navigation";
import type { Entry } from "../library/model";

export type Draft = Pick<Entry, "name" | "summary" | "body" | "rule"> & {
  folder: string;
  folderPath?: readonly string[];
  /** The entry's full path as opened; absent for a new entry. */
  path?: string;
  reviewBy?: NonNullable<DatePickerProps["value"]>;
  /** The files the entry already holds that this change keeps. */
  attachments?: Entry["attachments"];
  attachmentFile?: File;
};
export const newEntryDraft: Draft = {
  name: "",
  summary: "",
  body: "",
  folder: "",
};
export function ruleImpact(
  t: Translate,
  format: Formats,
  used: number,
  max: number,
  before: string,
  after: string,
) {
  const formatPercent = (percentage: number) =>
    format.number(percentage, { maximumFractionDigits: 2 });
  const difference = Array.from(after).length - Array.from(before).length;
  const next = Math.max(0, used + difference);
  const share = (size: number) => (max > 0 ? (size / max) * 100 : 0);
  const beforeText = formatPercent(share(used));
  const afterText = formatPercent(share(next));
  return {
    next: share(next),
    text:
      beforeText === afterText
        ? t("web.library.editor.ruleImpactUnchanged", { percent: afterText })
        : t("web.library.editor.ruleImpactText", {
            before: beforeText,
            after: afterText,
          }),
    restriction:
      max > 0 && next > max && difference > 0
        ? t("web.library.editor.ruleImpactRestriction", {
            needed: formatPercent(share(difference)),
            left: formatPercent(share(Math.max(0, max - used))),
          })
        : undefined,
  };
}

export function seedDraft(entry: Entry, folder: string): Draft {
  return {
    name: entry.name,
    summary: entry.summary,
    body: entry.body,
    rule: entry.rule,
    folder,
    reviewBy: entry.reviewBy,
    attachments: entry.attachments,
  };
}

export function slugifyKnowledgeSegment(value: string): string {
  return value
    .normalize("NFC")
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{M}\p{N}._-]+/gu, "-")
    .replace(/-+/g, "-")
    .replace(/^-+|-+$/g, "");
}

export function customFolderPathSegments(
  folder: string,
  rootName: string,
): string[] | undefined {
  const trimmed = folder.trim();
  if (!trimmed || trimmed === rootName) return [];
  // A folder's name is its path segment, so it stays as typed.
  const parts = trimmed
    .split("/")
    .map((part) => part.trim().replace(/\s+/gu, " "))
    .filter(Boolean);
  if (
    parts.length === 0 ||
    parts.some((part) => part === "." || part === "..")
  ) {
    return undefined;
  }
  return parts;
}

export function sameEntryPath(
  first: Pick<Draft, "folder" | "folderPath" | "name">,
  second: Pick<Draft, "folder" | "folderPath" | "name">,
) {
  const normalized = (value: string) => value.trim().toLowerCase();
  const sameFolder =
    first.folderPath !== undefined && second.folderPath !== undefined
      ? sameFolderPaths(first.folderPath, second.folderPath, true)
      : normalized(first.folder) === normalized(second.folder);
  return sameFolder && normalized(first.name) === normalized(second.name);
}

export const cleanPaste = (text: string) => {
  let removed = 0;
  const value = text.replace(
    /\b(?:sk-[a-zA-Z0-9_-]{16,}|ghp_[a-zA-Z0-9_]{20,}|AKIA[A-Z0-9]{16})\b/g,
    () => {
      removed += 1;
      return "";
    },
  );
  return { value, removed };
};

export function sameFolderPaths(
  first?: readonly string[],
  second?: readonly string[],
  ignoreCase = false,
): boolean {
  if (first === undefined && second === undefined) return true;
  if (!first || !second || first.length !== second.length) return false;
  return first.every((segment, index) => {
    const other = second[index];
    if (other === undefined) return false;
    return ignoreCase
      ? segment.toLowerCase() === other.toLowerCase()
      : segment === other;
  });
}

function sameAttachmentKeys(
  first?: Entry["attachments"],
  second?: Entry["attachments"],
): boolean {
  if (first === second) return true;
  const a = first?.map(attachmentKey) ?? [];
  const b = second?.map(attachmentKey) ?? [];
  if (a.length !== b.length) return false;
  return a.every((key, index) => key === b[index]);
}

export function hasDraftChanges(draft: Draft, original: Draft): boolean {
  return (
    draft.name.trim() !== original.name.trim() ||
    draft.summary.trim() !== original.summary.trim() ||
    draft.body !== original.body ||
    draft.folder !== original.folder ||
    !sameFolderPaths(draft.folderPath, original.folderPath) ||
    Boolean(draft.rule) !== Boolean(original.rule) ||
    draft.reviewBy !== original.reviewBy ||
    !sameAttachmentKeys(draft.attachments, original.attachments) ||
    draft.attachmentFile !== original.attachmentFile
  );
}

/** What a newer version can change under an open draft. */
export type EntryParts = {
  path: string;
  name: string;
  summary: string;
  body: string;
  rule: boolean;
  folder: string;
  folderPath?: readonly string[];
  attachments?: Entry["attachments"];
};

// Pages and actions build a file's address from slugs or from ids, so only its id names it.
export function attachmentKey({
  id,
  href,
}: NonNullable<Entry["attachments"]>[number]) {
  return id ?? href;
}

/** The newer version's files, without those the draft removed. */
function keptFiles(draft: Draft, base: Draft, latest: Entry["attachments"]) {
  const removed = new Set(base.attachments?.map(attachmentKey));
  for (const file of draft.attachments ?? [])
    removed.delete(attachmentKey(file));
  return latest?.filter((file) => !removed.has(attachmentKey(file)));
}

/** A draft changed while its save was on the way, moved onto the files that save left. */
export function ontoSavedFiles(
  draft: Draft,
  sent: Draft,
  saved: Entry["attachments"],
): Draft {
  const kept = new Set(draft.attachments?.map(attachmentKey));
  const removed = sent.attachments?.some(
    (file) => !kept.has(attachmentKey(file)),
  );
  return {
    ...draft,
    // Unchanged files keep the same array, which `hasDraftChanges` compares.
    attachments: removed ? keptFiles(draft, sent, saved) : saved,
    attachmentFile:
      draft.attachmentFile === sent.attachmentFile
        ? undefined
        : draft.attachmentFile,
  };
}

export function draftChanges(draft: Draft, base: Draft) {
  return {
    name: draft.name.trim() !== base.name.trim(),
    summary: draft.summary.trim() !== base.summary.trim(),
    body: draft.body !== base.body,
    folder:
      draft.folderPath !== undefined && base.folderPath !== undefined
        ? !sameFolderPaths(draft.folderPath, base.folderPath)
        : draft.folder !== base.folder,
    rule: Boolean(draft.rule) !== Boolean(base.rule),
    removedFiles:
      (draft.attachments?.length ?? 0) < (base.attachments?.length ?? 0),
    newFile: draft.attachmentFile !== undefined,
  };
}

export type KnowledgeDraftTarget =
  | { mode: "landing" | "folder"; path: readonly string[] }
  | {
      mode: "entry";
      path: readonly string[];
      entry: Pick<Entry, "id" | "removed" | "proposed">;
      version?: number;
      moved?: true;
    }
  | {
      mode: "history";
      path: readonly string[];
      entry: Pick<Entry, "id">;
      selected: number;
      moved?: true;
    };

export type RemoveTarget = { entryId: string; version: number; name: string };

/** Keeps the previously shown entry while an editor is open and another record takes its path. */
export function resolveKeptKnowledge<T extends KnowledgeDraftTarget>(
  held: T | undefined,
  resolved: T | undefined,
  editorOpen: boolean,
) {
  const replaced =
    editorOpen &&
    held?.mode === "entry" &&
    resolved !== undefined &&
    (resolved.mode !== "entry" || resolved.entry.id !== held.entry.id);
  const sameEntryMoved =
    editorOpen &&
    held?.mode === "entry" &&
    resolved?.mode === "entry" &&
    resolved.entry.id === held.entry.id &&
    Boolean(resolved.moved);
  const kept = replaced || sameEntryMoved;
  const shown = kept ? held : (resolved ?? held);
  const gone = !resolved || replaced;
  const routeKey = shown
    ? viewStateKey(
        shown.mode,
        shown.path.join("/").toLowerCase(),
        shown.mode === "entry" || shown.mode === "history"
          ? shown.entry.id
          : null,
      )
    : undefined;
  return { replaced, kept, shown, gone, routeKey };
}

/** True only while the open Remove dialog still points at the exact entry and version it opened with. */
export function removeTargetMatches(
  target: RemoveTarget | undefined,
  resolved: KnowledgeDraftTarget,
  gone: boolean,
  canEditHere: boolean,
): boolean {
  return (
    target !== undefined &&
    !gone &&
    canEditHere &&
    resolved.mode === "entry" &&
    !resolved.entry.removed &&
    !resolved.entry.proposed &&
    resolved.entry.id === target.entryId &&
    (resolved.version ?? 1) === target.version
  );
}

export function removeInterruption(
  t: Translate,
  target: RemoveTarget,
  resolved: KnowledgeDraftTarget,
  gone: boolean,
  canRemove: boolean,
  unconfirmed = false,
) {
  if (resolved.mode !== "entry" || resolved.entry.id !== target.entryId) return;
  const name = `\u2068${target.name}\u2069`;
  if (unconfirmed) return t("web.library.client.removeUnconfirmed", { name });
  if (gone || resolved.entry.removed)
    return t("web.library.client.removeEntryGone", { name });
  if (!canRemove) return t("web.library.client.removeAccessChanged", { name });
  return t("web.library.client.removeVersionChanged", {
    name,
    version: resolved.version ?? 1,
  });
}

/** Moves a draft onto the newer version, keeping the person's own changes if `keep`. */
export function rebaseDraft(
  draft: Draft,
  base: Draft,
  latest: EntryParts,
  keep: boolean,
): { base: Draft; draft: Draft } {
  const next: Draft = { ...base, ...latest };
  if (!keep) return { base: next, draft: next };
  const mine = draftChanges(draft, base);
  const folder = mine.folder && draftChanges(draft, next).folder ? draft : next;
  return {
    base: next,
    draft: {
      ...draft,
      path: latest.path,
      name: mine.name ? draft.name : latest.name,
      summary: mine.summary ? draft.summary : latest.summary,
      body: mine.body ? draft.body : latest.body,
      rule: mine.rule ? draft.rule : latest.rule,
      folder: folder.folder,
      folderPath: folder.folderPath,
      attachments: keptFiles(draft, base, latest.attachments),
    },
  };
}
