"use client";

import { useEffect } from "react";

type Entry = {
  viewer: string;
  namespaceId: string;
  path: string;
  text: string;
};

// In-memory only (no browser storage): survives a transient RSC 503 retry on the same URL.
const entries = new Map<string, Entry>();

function keyOf(viewer: string, namespaceId: string, requestId: string) {
  return `${String(viewer.length)}:${viewer}${String(namespaceId.length)}:${namespaceId}${requestId}`;
}

function currentPath() {
  return typeof window === "undefined" ? "" : window.location.pathname;
}

export function readMemoryDrafts(
  viewer: string,
  namespaceId: string,
): Record<string, string> {
  const path = currentPath();
  if (!path) return {};
  const result: Record<string, string> = {};
  for (const [key, entry] of entries) {
    if (entry.viewer !== viewer || entry.namespaceId !== namespaceId) continue;
    if (entry.path !== path) {
      entries.delete(key);
      continue;
    }
    const prefix = `${String(viewer.length)}:${viewer}${String(namespaceId.length)}:${namespaceId}`;
    if (key.startsWith(prefix)) result[key.slice(prefix.length)] = entry.text;
  }
  return result;
}

export function writeMemoryDraft(
  viewer: string,
  namespaceId: string,
  requestId: string,
  text: string,
) {
  const key = keyOf(viewer, namespaceId, requestId);
  if (!text) {
    entries.delete(key);
    return;
  }
  const path = currentPath();
  if (!path) return;
  entries.set(key, { viewer, namespaceId, path, text });
}

export function clearMemoryDraft(
  viewer: string,
  namespaceId: string,
  requestId: string,
) {
  entries.delete(keyOf(viewer, namespaceId, requestId));
}

export function clearMemoryDraftsForPath(viewer?: string) {
  const path = currentPath();
  for (const [key, entry] of entries) {
    if (entry.path === path || (viewer && entry.viewer !== viewer))
      entries.delete(key);
  }
}

export function ClearMemoryDrafts({ viewer }: { viewer?: string }) {
  useEffect(() => {
    clearMemoryDraftsForPath(viewer);
  }, [viewer]);
  return null;
}
