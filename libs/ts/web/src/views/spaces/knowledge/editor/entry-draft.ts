import type { DatePickerProps } from "@lorebay/ui/date-picker";
import type { Formats } from "@lorebay/ui/format";
import type { Translate } from "@lorebay/ui/messages";
import type { Entry } from "../library/model";

export type Draft = Pick<Entry, "name" | "summary" | "body" | "rule"> & {
  folder: string;
  folderPath?: readonly string[];
  /** The entry's full path as opened; absent for a new entry. */
  path?: string;
  reviewBy?: NonNullable<DatePickerProps["value"]>;
  attachment?: string;
  attachmentHref?: string;
  attachmentFile?: File;
  attachedBy?: { name: string; date: string };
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
  return {
    next: share(next),
    text: t("web.library.editor.ruleImpactText", {
      before: formatPercent(share(used)),
      after: formatPercent(share(next)),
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
    attachment: entry.attachment?.name,
    attachmentHref: entry.attachment?.href,
    attachedBy: entry.attachment && {
      name: entry.attachment.by,
      date: entry.attachment.date,
    },
  };
}

export function slugifyKnowledgeSegment(value: string): string {
  return value
    .trim()
    .toLowerCase()
    .replace(/[^\p{L}\p{N}._-]+/gu, "-")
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

export function hasDraftChanges(draft: Draft, original: Draft): boolean {
  return (
    draft.name !== original.name ||
    draft.summary !== original.summary ||
    draft.body !== original.body ||
    draft.folder !== original.folder ||
    !sameFolderPaths(draft.folderPath, original.folderPath) ||
    Boolean(draft.rule) !== Boolean(original.rule) ||
    draft.reviewBy !== original.reviewBy ||
    draft.attachment !== original.attachment ||
    draft.attachmentHref !== original.attachmentHref ||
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
};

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
  };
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
    },
  };
}
