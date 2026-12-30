"use client";

import { useContext, useEffect, useRef } from "react";

import type { SearchKind } from "../api/search";
import { FrameContext } from "./frame-context";
import { useWebSettings } from "./web-settings";

export const recentVisitsStorageKey = "lorebay.recent.v1";
export const recentVisitsChangedEvent = "lorebay:recent-visits-changed";

const validKinds = new Set<string>([
  "space",
  "goal",
  "task",
  "knowledge",
  "file",
  "request",
]);

/** ID-only record reference (plus Knowledge folder path for scoped lookup); title and destination always resolve under current access. */
export interface RecentVisitEntry {
  readonly id: string;
  readonly kind: SearchKind;
  readonly spaceId: string;
  readonly folder?: string;
}

type StoredVisits = Record<string, RecentVisitEntry[]>;

function bucketKey(viewerId: string, namespaceId: string): string {
  return `${viewerId}:${namespaceId}`;
}

function readAll(): StoredVisits {
  if (typeof window === "undefined") return {};
  try {
    const raw = window.localStorage.getItem(recentVisitsStorageKey);
    if (!raw) return {};
    const parsed: unknown = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed))
      return {};
    return parsed as StoredVisits;
  } catch {
    return {};
  }
}

function writeAll(all: StoredVisits): void {
  if (typeof window === "undefined") return;
  try {
    if (Object.keys(all).length === 0)
      window.localStorage.removeItem(recentVisitsStorageKey);
    else
      window.localStorage.setItem(recentVisitsStorageKey, JSON.stringify(all));
    window.dispatchEvent(new Event(recentVisitsChangedEvent));
  } catch {
    // Blocked or full browser storage simply skips local recent history.
  }
}

function isValidEntry(value: unknown): value is RecentVisitEntry {
  if (!value || typeof value !== "object") return false;
  const entry = value as Record<string, unknown>;
  return (
    typeof entry.id === "string" &&
    entry.id.length > 0 &&
    typeof entry.spaceId === "string" &&
    entry.spaceId.length > 0 &&
    typeof entry.kind === "string" &&
    validKinds.has(entry.kind) &&
    (entry.folder === undefined || typeof entry.folder === "string")
  );
}

export function readRecentVisits(
  viewerId: string,
  namespaceId: string,
  limit: number,
): RecentVisitEntry[] {
  const bucket = readAll()[bucketKey(viewerId, namespaceId)];
  if (!Array.isArray(bucket)) return [];
  return bucket.filter(isValidEntry).slice(0, Math.max(0, limit));
}

export function recordRecentVisit(
  viewerId: string,
  namespaceId: string,
  entry: RecentVisitEntry,
  limit: number,
): void {
  if (!viewerId || !namespaceId || !isValidEntry(entry) || limit <= 0) return;
  const all = readAll();
  const key = bucketKey(viewerId, namespaceId);
  const existing = Array.isArray(all[key]) ? all[key].filter(isValidEntry) : [];
  const next: RecentVisitEntry[] = [
    entry.folder !== undefined
      ? {
          id: entry.id,
          kind: entry.kind,
          spaceId: entry.spaceId,
          folder: entry.folder,
        }
      : { id: entry.id, kind: entry.kind, spaceId: entry.spaceId },
    ...existing.filter(
      (item) => !(item.kind === entry.kind && item.id === entry.id),
    ),
  ].slice(0, limit);
  all[key] = next;
  writeAll(all);
}

export function forgetRecentVisits(
  viewerId: string,
  namespaceId: string,
  ids: readonly string[],
): void {
  if (!ids.length) return;
  const gone = new Set(ids);
  const all = readAll();
  const key = bucketKey(viewerId, namespaceId);
  const existing = Array.isArray(all[key]) ? all[key].filter(isValidEntry) : [];
  const next = existing.filter((item) => !gone.has(item.id));
  if (next.length === existing.length) return;
  if (next.length === 0) {
    writeAll(
      Object.fromEntries(
        Object.entries(all).filter(([entryKey]) => entryKey !== key),
      ),
    );
    return;
  }
  all[key] = next;
  writeAll(all);
}

export function clearAllRecentVisits(): void {
  if (typeof window === "undefined") return;
  try {
    window.localStorage.removeItem(recentVisitsStorageKey);
    window.dispatchEvent(new Event(recentVisitsChangedEvent));
  } catch {
    // Ignore storage removal errors during sign-out.
  }
}

/** Records an authorized target once it is actually visible on screen. */
export function RecentVisit({
  kind,
  id,
  spaceId,
  folder,
}: {
  kind: SearchKind;
  id: string;
  spaceId: string;
  folder?: string;
}) {
  const context = useContext(FrameContext);
  const limit = useWebSettings().lists.recentVisits;
  const viewerId = context?.reader;
  const namespaceId = context?.frame.namespace.id;
  const restricted = context?.frame.restrictedTo != null;
  const sent = useRef<string | undefined>(undefined);
  const token = `${viewerId ?? ""}:${namespaceId ?? ""}:${kind}:${spaceId}:${id}:${folder ?? ""}`;

  useEffect(() => {
    if (!viewerId || !namespaceId || restricted || !id || !spaceId) return;
    const record = () => {
      if (document.visibilityState !== "visible" || sent.current === token)
        return;
      sent.current = token;
      recordRecentVisit(
        viewerId,
        namespaceId,
        folder !== undefined
          ? { id, kind, spaceId, folder }
          : { id, kind, spaceId },
        limit,
      );
    };
    record();
    document.addEventListener("visibilitychange", record);
    return () => {
      document.removeEventListener("visibilitychange", record);
    };
  }, [
    viewerId,
    namespaceId,
    restricted,
    id,
    kind,
    spaceId,
    folder,
    limit,
    token,
  ]);

  return null;
}

/** Removes an ID from local recent history once a removed target is shown. */
export function ForgetRecentVisit({ id }: { id: string }) {
  const context = useContext(FrameContext);
  const viewerId = context?.reader;
  const namespaceId = context?.frame.namespace.id;
  useEffect(() => {
    if (!viewerId || !namespaceId || !id) return;
    forgetRecentVisits(viewerId, namespaceId, [id]);
  }, [viewerId, namespaceId, id]);
  return null;
}
