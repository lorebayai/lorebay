import { useCallback, useSyncExternalStore } from "react";
import type { Entry } from "../library/model";
import { attachmentKey, type Draft } from "./entry-draft";

export type StoredDraft = Omit<
  Draft,
  "attachmentFile" | "path" | "attachments"
> & {
  attachmentKeys?: string[];
};

export type StoredEntryDraft = {
  draft: StoredDraft;
  base: StoredDraft;
  baseVersion: number;
  savedAt: number;
};

const changes = new EventTarget();
const cache = new Map<string, StoredEntryDraft | null>();

export function knowledgeDraftKey(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
): string {
  return [
    "lorebay.knowledge-draft",
    viewerPersonId,
    namespaceId,
    spaceId,
    entryId,
  ]
    .map(encodeURIComponent)
    .join(":");
}

export function toStoredDraft(draft: Draft): StoredDraft {
  return {
    name: draft.name,
    summary: draft.summary,
    body: draft.body,
    rule: draft.rule,
    folder: draft.folder,
    ...(draft.folderPath ? { folderPath: [...draft.folderPath] } : {}),
    ...(draft.reviewBy !== undefined ? { reviewBy: draft.reviewBy } : {}),
    ...(draft.attachments
      ? { attachmentKeys: draft.attachments.map(attachmentKey) }
      : {}),
  };
}

export function rehydrateDraft(
  stored: StoredDraft,
  live: { path?: string; attachments?: Entry["attachments"] },
): Draft {
  const keys = stored.attachmentKeys;
  let attachments: Entry["attachments"] | undefined;
  if (live.attachments) {
    if (!keys) attachments = live.attachments;
    else {
      const wanted = new Set(keys);
      const matched = live.attachments.filter((file) =>
        wanted.has(attachmentKey(file)),
      );
      attachments =
        matched.length === live.attachments.length ? live.attachments : matched;
    }
  }
  return {
    name: stored.name,
    summary: stored.summary,
    body: stored.body,
    rule: stored.rule,
    folder: stored.folder,
    ...(stored.folderPath ? { folderPath: [...stored.folderPath] } : {}),
    ...(live.path !== undefined ? { path: live.path } : {}),
    ...(stored.reviewBy !== undefined ? { reviewBy: stored.reviewBy } : {}),
    ...(attachments !== undefined ? { attachments } : {}),
  };
}

function parseStoredDraft(value: unknown): StoredDraft | undefined {
  if (!value || typeof value !== "object") return undefined;
  const record = value as Record<string, unknown>;
  if (
    typeof record.name !== "string" ||
    typeof record.summary !== "string" ||
    typeof record.body !== "string" ||
    typeof record.folder !== "string"
  )
    return undefined;
  const folderPath = Array.isArray(record.folderPath)
    ? record.folderPath.filter(
        (item): item is string => typeof item === "string",
      )
    : undefined;
  const attachmentKeys = Array.isArray(record.attachmentKeys)
    ? record.attachmentKeys.filter(
        (item): item is string => typeof item === "string",
      )
    : undefined;
  return {
    name: record.name,
    summary: record.summary,
    body: record.body,
    rule: Boolean(record.rule),
    folder: record.folder,
    ...(folderPath ? { folderPath } : {}),
    ...(typeof record.reviewBy === "string"
      ? { reviewBy: record.reviewBy }
      : {}),
    ...(attachmentKeys ? { attachmentKeys } : {}),
  };
}

function parseStoredEntryDraft(
  raw: string | null,
): StoredEntryDraft | undefined {
  if (!raw) return undefined;
  try {
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return undefined;
    const record = parsed as Record<string, unknown>;
    const draft = parseStoredDraft(record.draft);
    const base = parseStoredDraft(record.base);
    if (
      !draft ||
      !base ||
      typeof record.baseVersion !== "number" ||
      typeof record.savedAt !== "number"
    )
      return undefined;
    return {
      draft,
      base,
      baseVersion: record.baseVersion,
      savedAt: record.savedAt,
    };
  } catch {
    return undefined;
  }
}

export function readKnowledgeDraft(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
): StoredEntryDraft | undefined {
  if (!viewerPersonId || !namespaceId || !spaceId || !entryId) return undefined;
  const key = knowledgeDraftKey(viewerPersonId, namespaceId, spaceId, entryId);
  if (cache.has(key)) return cache.get(key) ?? undefined;
  try {
    const parsed = parseStoredEntryDraft(window.localStorage.getItem(key));
    cache.set(key, parsed ?? null);
    return parsed;
  } catch {
    return undefined;
  }
}

export function saveKnowledgeDraft(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
  value: { draft: Draft; base: Draft; baseVersion: number },
): boolean {
  if (!viewerPersonId || !namespaceId || !spaceId || !entryId) return false;
  const key = knowledgeDraftKey(viewerPersonId, namespaceId, spaceId, entryId);
  const entry: StoredEntryDraft = {
    draft: toStoredDraft(value.draft),
    base: toStoredDraft(value.base),
    baseVersion: value.baseVersion,
    savedAt: Date.now(),
  };
  try {
    window.localStorage.setItem(key, JSON.stringify(entry));
    cache.set(key, entry);
    changes.dispatchEvent(new Event(key));
    return true;
  } catch {
    return false;
  }
}

export function deleteKnowledgeDraft(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
): void {
  if (!viewerPersonId || !namespaceId || !spaceId || !entryId) return;
  const key = knowledgeDraftKey(viewerPersonId, namespaceId, spaceId, entryId);
  cache.set(key, null);
  try {
    window.localStorage.removeItem(key);
  } catch {
    // Storage can be unavailable inside an embedded workspace.
  }
  changes.dispatchEvent(new Event(key));
}

export function useKnowledgeDraft(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string | undefined,
): StoredEntryDraft | undefined {
  const key =
    viewerPersonId && namespaceId && spaceId && entryId
      ? knowledgeDraftKey(viewerPersonId, namespaceId, spaceId, entryId)
      : "";
  const subscribe = useCallback(
    (listener: () => void) => {
      if (!key) return () => undefined;
      const onStorage = (event: StorageEvent) => {
        if (event.key !== key) return;
        cache.delete(key);
        listener();
      };
      changes.addEventListener(key, listener);
      window.addEventListener("storage", onStorage);
      return () => {
        changes.removeEventListener(key, listener);
        window.removeEventListener("storage", onStorage);
      };
    },
    [key],
  );
  const snapshot = useCallback(
    () =>
      entryId
        ? readKnowledgeDraft(viewerPersonId, namespaceId, spaceId, entryId)
        : undefined,
    [viewerPersonId, namespaceId, spaceId, entryId],
  );
  return useSyncExternalStore(subscribe, snapshot, () => undefined);
}
