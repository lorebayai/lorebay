"use client";

import { useEffect } from "react";

export type MemoryDraftOwner = {
  viewer: string;
  namespaceId: string;
  /** Separates concurrent editors on one page (for example inline task vs drawer). */
  slot: "inbox" | "task" | "request-page" | "request-drawer";
  spaceId?: string;
  containerId?: string;
};

export type MemoryDraftEntry = {
  text: string;
  title?: string;
};

export type SavedInboxSelection = {
  id: string;
  space: { id: string } | null;
  section: "queue" | "resolved" | "all";
  addressed?: string;
};

type StoredDraft = {
  viewer: string;
  namespaceId: string;
  slot: MemoryDraftOwner["slot"];
  spaceId?: string;
  containerId?: string;
  path: string;
  text: string;
  title?: string;
};

type StoredSelection = {
  viewer: string;
  namespaceId: string;
  path: string;
  selection: SavedInboxSelection;
};

// In-memory only (no browser storage): survives a transient RSC 503 retry in place.
const entries = new Map<string, StoredDraft>();
const inboxSelections = new Map<string, StoredSelection>();

function part(value: string) {
  return `${String(value.length)}:${value}`;
}

function ownerPrefix(owner: MemoryDraftOwner) {
  return (
    part(owner.viewer) +
    part(owner.namespaceId) +
    part(owner.slot) +
    part(owner.spaceId ?? "") +
    part(owner.containerId ?? "")
  );
}

function keyOf(owner: MemoryDraftOwner, requestId: string) {
  return `${ownerPrefix(owner)}${requestId}`;
}

function inboxSelectionKey(viewer: string, namespaceId: string) {
  return `${part(viewer)}${part(namespaceId)}`;
}

function currentPath() {
  return typeof window === "undefined" ? "" : window.location.pathname;
}

function matchesOwner(entry: StoredDraft, owner: MemoryDraftOwner) {
  return (
    entry.viewer === owner.viewer &&
    entry.namespaceId === owner.namespaceId &&
    entry.slot === owner.slot &&
    entry.spaceId === owner.spaceId &&
    entry.containerId === owner.containerId
  );
}

export function readMemoryDraftEntries(
  owner: MemoryDraftOwner,
): Record<string, MemoryDraftEntry> {
  const path = currentPath();
  if (!path) return {};
  const prefix = ownerPrefix(owner);
  const result: Record<string, MemoryDraftEntry> = {};
  for (const [key, entry] of entries) {
    if (!matchesOwner(entry, owner)) continue;
    if (entry.path !== path) {
      entries.delete(key);
      continue;
    }
    if (key.startsWith(prefix)) {
      result[key.slice(prefix.length)] = {
        text: entry.text,
        ...(entry.title ? { title: entry.title } : {}),
      };
    }
  }
  return result;
}

export function readMemoryDrafts(
  owner: MemoryDraftOwner,
): Record<string, string> {
  const result: Record<string, string> = {};
  for (const [id, entry] of Object.entries(readMemoryDraftEntries(owner))) {
    result[id] = entry.text;
  }
  return result;
}

export function hasMemoryDraft(
  owner: MemoryDraftOwner,
  requestId: string,
): boolean {
  const path = currentPath();
  if (!path) return false;
  const entry = entries.get(keyOf(owner, requestId));
  return Boolean(entry && entry.path === path && entry.text.trim());
}

export function writeMemoryDraft(
  owner: MemoryDraftOwner,
  requestId: string,
  text: string,
  title?: string,
) {
  const key = keyOf(owner, requestId);
  if (!text) {
    entries.delete(key);
    if (owner.slot === "inbox") {
      clearMemoryInboxSelectionIfMatches(
        owner.viewer,
        owner.namespaceId,
        requestId,
      );
    }
    return;
  }
  const path = currentPath();
  if (!path) return;
  const previousTitle = entries.get(key)?.title;
  const nextTitle = title ?? previousTitle;
  entries.set(key, {
    viewer: owner.viewer,
    namespaceId: owner.namespaceId,
    slot: owner.slot,
    spaceId: owner.spaceId,
    containerId: owner.containerId,
    path,
    text,
    ...(nextTitle ? { title: nextTitle } : {}),
  });
}

export function clearMemoryDraft(owner: MemoryDraftOwner, requestId: string) {
  entries.delete(keyOf(owner, requestId));
  if (owner.slot === "inbox") {
    clearMemoryInboxSelectionIfMatches(
      owner.viewer,
      owner.namespaceId,
      requestId,
    );
  }
}

export function clearMemoryDraftIfMatches(
  owner: MemoryDraftOwner,
  requestId: string,
  sentText: string,
) {
  const key = keyOf(owner, requestId);
  const entry = entries.get(key);
  if (!entry || entry.text.trim() !== sentText) return;
  entries.delete(key);
  if (owner.slot === "inbox") {
    clearMemoryInboxSelectionIfMatches(
      owner.viewer,
      owner.namespaceId,
      requestId,
    );
  }
}

export function readMemoryInboxSelection(
  viewer: string,
  namespaceId: string,
): SavedInboxSelection | undefined {
  const path = currentPath();
  if (!path) return undefined;
  const key = inboxSelectionKey(viewer, namespaceId);
  const entry = inboxSelections.get(key);
  if (!entry) return undefined;
  if (entry.path !== path) {
    inboxSelections.delete(key);
    return undefined;
  }
  return entry.selection;
}

export function writeMemoryInboxSelection(
  viewer: string,
  namespaceId: string,
  selection: SavedInboxSelection | undefined,
) {
  const key = inboxSelectionKey(viewer, namespaceId);
  if (!selection) {
    inboxSelections.delete(key);
    return;
  }
  const path = currentPath();
  if (!path) return;
  inboxSelections.set(key, { viewer, namespaceId, path, selection });
}

export function clearMemoryInboxSelectionIfMatches(
  viewer: string,
  namespaceId: string,
  requestId: string,
) {
  const key = inboxSelectionKey(viewer, namespaceId);
  if (inboxSelections.get(key)?.selection.id === requestId) {
    inboxSelections.delete(key);
  }
}

export function clearMemoryDraftsForPath(viewer?: string) {
  const path = currentPath();
  for (const [key, entry] of entries) {
    if (entry.path === path || (viewer && entry.viewer !== viewer))
      entries.delete(key);
  }
  for (const [key, entry] of inboxSelections) {
    if (entry.path === path || (viewer && entry.viewer !== viewer))
      inboxSelections.delete(key);
  }
}

export function ClearMemoryDrafts({ viewer }: { viewer?: string }) {
  useEffect(() => {
    clearMemoryDraftsForPath(viewer);
  }, [viewer]);
  return null;
}
