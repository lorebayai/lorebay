"use client";

import type { ExportRecord } from "../../api/exports";
import type { ExportScope } from "../../views/export/export-row";
import { ExportView } from "../../views/export/export-view";
import { useExport } from "./use-export";

export function ExportClient({
  scope,
  shownNamespaceId,
  initial,
  webBase,
  timeZone,
  readAt,
  title,
}: {
  readonly scope: ExportScope;
  readonly shownNamespaceId: string;
  readonly initial: ExportRecord | null;
  readonly webBase: string;
  readonly timeZone: string;
  readonly readAt: number;
  readonly title?: string;
}) {
  const state = useExport({
    scope,
    shownNamespaceId,
    initial,
    allowed: true,
    webBase,
    timeZone,
    readAt,
  });
  if (!state.row) return null;
  return <ExportView title={title} row={state.row} dialog={state.dialog} />;
}
