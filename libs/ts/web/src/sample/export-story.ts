import { world } from "@lorebay/ui/story-data";

import type { ExportRecord } from "../api/exports";
import type { ExportScope } from "../views/export/export-row";

export const sampleExportNow = Date.parse("2026-12-01T14:15:00Z");

export const sampleExportOwnerId =
  world.people.find(({ name }) => name === world.me.name)?.id ??
  world.me.personal;

export const sampleOrgExportStarter =
  world.people.find(({ id }) => id === "jordan")?.name ?? world.me.name;

export function sampleExportRecord(
  state:
    | "running"
    | "ready"
    | "idle"
    | "other"
    | "ready-to-start"
    | "already-running",
  scope: ExportScope,
  spaceSlug?: string,
  namespaceSlug?: string,
): ExportRecord | null {
  const namespace =
    namespaceSlug ??
    (scope.kind === "personal" ? world.me.personal : world.org.slug);
  const space = scope.kind === "space" ? (spaceSlug ?? scope.spaceId) : null;
  const name = scope.kind === "personal" ? world.me.name : scope.name;
  if (state === "running") {
    return {
      id: "00000000-0000-7000-8000-000000000001",
      scope: scope.kind === "space" ? "space" : "namespace",
      namespace,
      space,
      name,
      state: "running",
      progress: { done: 12, total: 40 },
      started_by: sampleExportOwnerId,
      started_at: "2026-12-01T14:10:00Z",
      ready_at: null,
      expires_at: null,
      size: null,
    };
  }
  if (state === "ready") {
    return {
      id: "00000000-0000-7000-8000-000000000002",
      scope: scope.kind === "space" ? "space" : "namespace",
      namespace,
      space,
      name,
      state: "ready",
      progress: null,
      started_by: sampleExportOwnerId,
      started_at: "2026-12-01T14:00:00Z",
      ready_at: "2026-12-01T14:10:00Z",
      expires_at: "2026-12-03T14:15:00Z",
      size: Math.round(14.2 * 1024 * 1024),
    };
  }
  return null;
}
