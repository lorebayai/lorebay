"use client";

import { isTextRead, showRest } from "@lorebay/ui/read-first";
import { resultPartReadKey } from "../../requests/read-first-keys";
import type { TaskView } from "./use-task";

// Result ids are UUIDs or slugs; the colon keeps the summary tab from naming a file.
const SUMMARY = ":summary";

export interface UnreadResultPart {
  partId: string;
  key: string;
}

export type ResultReadSubject = {
  spaceId: string;
  scene: { id: string; kind: string };
  content: {
    delivered?: {
      markdown?: string;
      document?: unknown;
      notices?: readonly unknown[];
    };
  };
  documents: readonly { id: string }[];
  files: readonly { id: string; group: string }[];
  failedDocuments: readonly { id: string }[];
  reading?: { fileId?: string };
};

export function isResultSummaryPart(partId: string): boolean {
  return partId === SUMMARY;
}

export function resultHasBody(view: ResultReadSubject): boolean {
  if (view.scene.kind !== "delivered") return false;
  const body = view.content.delivered;
  return Boolean(body?.markdown || body?.document || body?.notices?.length);
}

export function resultItemIds(view: ResultReadSubject): string[] {
  const requested = view.reading?.fileId;
  const ids = new Set<string>();
  for (const doc of view.documents) ids.add(doc.id);
  for (const file of view.files) {
    if (file.group === "review") ids.add(file.id);
  }
  for (const failed of view.failedDocuments) ids.add(failed.id);
  return [...ids].sort(
    (a, b) => Number(b === requested) - Number(a === requested),
  );
}

export function resultReadPartIds(view: ResultReadSubject): string[] {
  const hasBody = resultHasBody(view);
  const found = resultItemIds(view);
  if (hasBody && found.length > 0) return [SUMMARY, ...found];
  if (found.length > 0) return found;
  if (hasBody) return [SUMMARY];
  return [""];
}

export function unreadResultPart(
  view: ResultReadSubject & { version: number },
  version: number = view.version,
): UnreadResultPart | undefined {
  return resultReadPartIds(view)
    .map((partId) => ({
      partId,
      key: resultPartReadKey(view.spaceId, view.scene.id, version, partId),
    }))
    .find(({ key }) => !isTextRead(key));
}

export function canAcceptResultNow(
  view: TaskView,
  version: number = view.version,
): boolean {
  return (
    view.canAccept &&
    !view.readOnly &&
    !view.reviewReadOnly &&
    !view.stale &&
    !view.reviewConflict &&
    !view.reviewChanged &&
    !view.compareOpen &&
    version === view.latestVersion &&
    view.failedDocuments.length === 0 &&
    unreadResultPart(view, version) === undefined
  );
}

export function hiddenTextFilesCount(view: TaskView): number {
  const ids = new Set<string>();
  for (const file of view.files) {
    if (
      file.hiddenRun ||
      (file.hiddenRuns !== undefined && file.hiddenRuns > 0)
    )
      ids.add(file.id);
  }
  for (const { id, hidden } of view.result?.task.result.deliverables ?? []) {
    if (hidden.length) ids.add(id);
  }
  return ids.size;
}

export function hasUnavailableHiddenRuns(view: TaskView): boolean {
  return view.files.some((file) => Boolean(file.hiddenRunsUnavailable));
}

export function revealUnreadPart(
  view: TaskView,
  unread: UnreadResultPart,
  version: number,
  onExpand?: () => void,
): void {
  if (view.compareOpen) view.closeCompare();
  onExpand?.();
  if (view.version === version && unread.partId) {
    if (isResultSummaryPart(unread.partId)) view.closeFilePreview();
    else if (view.hasResultDocument(unread.partId))
      view.revealInReader(unread.partId);
    else view.openFilePreview(unread.partId);
  }
  requestAnimationFrame(() => showRest(unread.key));
}
