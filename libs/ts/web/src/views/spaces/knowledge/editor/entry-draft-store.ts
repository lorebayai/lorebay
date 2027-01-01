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
  revision: string;
};

export type SaveDraftResult =
  | { ok: true; entry: StoredEntryDraft }
  | { ok: false; reason: "unavailable" }
  | { ok: false; reason: "conflict"; current: StoredEntryDraft };

const changes = new EventTarget();
const cache = new Map<
  string,
  { raw: string | null; value: StoredEntryDraft | null }
>();

function makeRevision(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function")
    return crypto.randomUUID();
  return `${String(Date.now())}-${Math.random().toString(36).slice(2)}`;
}

function sameStringArray(
  a: readonly string[] | undefined,
  b: readonly string[] | undefined,
): boolean {
  if (a === b) return true;
  if (!a || !b || a.length !== b.length) return false;
  return a.every((item, index) => item === b[index]);
}

export function sameStoredDraft(a: StoredDraft, b: StoredDraft): boolean {
  return (
    a.name === b.name &&
    a.summary === b.summary &&
    a.body === b.body &&
    a.rule === b.rule &&
    a.folder === b.folder &&
    a.reviewBy === b.reviewBy &&
    sameStringArray(a.folderPath, b.folderPath) &&
    sameStringArray(a.attachmentKeys, b.attachmentKeys)
  );
}

export function matchesSavedDraft(
  saved: StoredEntryDraft | undefined,
  draft: Draft,
  base: Draft,
  baseVersion: number,
): boolean {
  if (!saved || draft.attachmentFile !== undefined) return false;
  return (
    saved.baseVersion === baseVersion &&
    sameStoredDraft(saved.draft, toStoredDraft(draft)) &&
    sameStoredDraft(saved.base, toStoredDraft(base))
  );
}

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
      revision:
        typeof record.revision === "string" && record.revision
          ? record.revision
          : String(record.savedAt),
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
  try {
    const raw = window.localStorage.getItem(key);
    const cached = cache.get(key);
    if (cached && cached.raw === raw) return cached.value ?? undefined;
    const parsed = parseStoredEntryDraft(raw);
    cache.set(key, { raw, value: parsed ?? null });
    return parsed;
  } catch {
    return undefined;
  }
}

export function saveKnowledgeDraftIfUnchanged(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
  value: { draft: Draft; base: Draft; baseVersion: number },
  expectedRevision: string | null | undefined,
): SaveDraftResult {
  if (!viewerPersonId || !namespaceId || !spaceId || !entryId)
    return { ok: false, reason: "unavailable" };
  const key = knowledgeDraftKey(viewerPersonId, namespaceId, spaceId, entryId);
  const current = readKnowledgeDraft(
    viewerPersonId,
    namespaceId,
    spaceId,
    entryId,
  );
  if (
    expectedRevision !== undefined &&
    current !== undefined &&
    current.revision !== expectedRevision
  ) {
    return { ok: false, reason: "conflict", current };
  }
  const entry: StoredEntryDraft = {
    draft: toStoredDraft(value.draft),
    base: toStoredDraft(value.base),
    baseVersion: value.baseVersion,
    savedAt: Date.now(),
    revision: makeRevision(),
  };
  try {
    const raw = JSON.stringify(entry);
    window.localStorage.setItem(key, raw);
    cache.set(key, { raw, value: entry });
    changes.dispatchEvent(new Event(key));
    return { ok: true, entry };
  } catch {
    return { ok: false, reason: "unavailable" };
  }
}

export function saveKnowledgeDraft(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
  value: { draft: Draft; base: Draft; baseVersion: number },
): boolean {
  return saveKnowledgeDraftIfUnchanged(
    viewerPersonId,
    namespaceId,
    spaceId,
    entryId,
    value,
    undefined,
  ).ok;
}

export function deleteKnowledgeDraftIfMatch(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
  match: string | ((stored: StoredEntryDraft) => boolean),
): boolean {
  if (!viewerPersonId || !namespaceId || !spaceId || !entryId) return false;
  const current = readKnowledgeDraft(
    viewerPersonId,
    namespaceId,
    spaceId,
    entryId,
  );
  if (!current) return false;
  const matches =
    typeof match === "string" ? current.revision === match : match(current);
  if (!matches) return false;
  const key = knowledgeDraftKey(viewerPersonId, namespaceId, spaceId, entryId);
  try {
    window.localStorage.removeItem(key);
    cache.set(key, { raw: null, value: null });
  } catch {
    // Storage can be unavailable inside an embedded workspace.
    return false;
  }
  changes.dispatchEvent(new Event(key));
  return true;
}

export function deleteKnowledgeDraft(
  viewerPersonId: string,
  namespaceId: string,
  spaceId: string,
  entryId: string,
): void {
  if (!viewerPersonId || !namespaceId || !spaceId || !entryId) return;
  const key = knowledgeDraftKey(viewerPersonId, namespaceId, spaceId, entryId);
  cache.set(key, { raw: null, value: null });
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
        if (event.key !== key && event.key !== null) return;
        cache.delete(key);
        listener();
      };
      changes.addEventListener(key, listener);
      window.addEventListener("storage", onStorage);
      // Catch writes made in another tab while this component was unsubscribed.
      const prev = cache.get(key);
      try {
        const raw = window.localStorage.getItem(key);
        if (prev && prev.raw !== raw) {
          cache.delete(key);
          listener();
        }
      } catch {
        // Storage can be unavailable inside an embedded workspace.
      }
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
