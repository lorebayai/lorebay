"use client";

import type { RoleChange } from "../../host";
import {
  clearResumesWhere,
  dropResume,
  freshSignInUrl,
  pruneResumes,
  readResume,
  saveResume,
  stripResumeParam,
} from "../../shell/resume";

export type RoleResumeEntry = {
  readonly action: "changeRole";
  readonly kind: "core" | "host";
  readonly key: string;
  readonly viewerId: string;
  readonly namespaceId: string;
  readonly personId: string;
  readonly role: string;
  readonly from: string;
  readonly confirm: boolean;
  readonly preview?: string;
  readonly sent?: boolean;
  readonly made: number;
};

function compareIds(a: string, b: string) {
  return a < b ? -1 : a > b ? 1 : 0;
}

/** Canonical string of a host role-change preview, independent of space and goal ordering. */
export function previewSignature(change: RoleChange): string {
  const preview = change.preview
    .map((effect) =>
      effect.kind === "space"
        ? {
            kind: "space" as const,
            space: { id: effect.space.id, name: effect.space.name },
            from: effect.from,
            to: effect.to,
            goals: [...effect.goals]
              .sort((a, b) => compareIds(a.id, b.id))
              .map(({ id, key }) => ({ id, key })),
            requests: effect.requests,
            lines: [...effect.lines],
          }
        : {
            kind: "private_spaces" as const,
            spaces: effect.spaces,
            goals: effect.goals,
            requests: effect.requests,
            lines: [...effect.lines],
          },
    )
    .sort((a, b) => {
      if (a.kind !== b.kind) return compareIds(a.kind, b.kind);
      if (a.kind === "space" && b.kind === "space")
        return compareIds(a.space.id, b.space.id);
      return 0;
    });
  return JSON.stringify({
    preview,
    hostLines: [...change.hostLines],
  });
}

function isRoleResumeEntry(
  raw: unknown,
  expectedKey: string,
): raw is RoleResumeEntry {
  if (typeof raw !== "object" || raw === null) return false;
  const entry = raw as Partial<RoleResumeEntry>;
  return (
    entry.action === "changeRole" &&
    (entry.kind === "core" || entry.kind === "host") &&
    entry.key === expectedKey &&
    typeof entry.viewerId === "string" &&
    entry.viewerId.length > 0 &&
    typeof entry.namespaceId === "string" &&
    entry.namespaceId.length > 0 &&
    typeof entry.personId === "string" &&
    entry.personId.length > 0 &&
    typeof entry.role === "string" &&
    entry.role.length > 0 &&
    typeof entry.from === "string" &&
    entry.from.length > 0 &&
    typeof entry.confirm === "boolean" &&
    (entry.preview === undefined || typeof entry.preview === "string") &&
    (entry.sent === undefined || typeof entry.sent === "boolean") &&
    typeof entry.made === "number"
  );
}

export const pruneRoleResumes = pruneResumes;
export const saveRoleResume: (entry: RoleResumeEntry) => boolean = saveResume;
export const dropRoleResume = dropResume;
export const stripRoleResumeParam = stripResumeParam;

export function readRoleResume(key: string): RoleResumeEntry | null {
  return readResume(key, isRoleResumeEntry);
}

export function clearRoleResumes() {
  clearResumesWhere(
    (raw) =>
      typeof raw === "object" &&
      raw !== null &&
      (raw as { action?: unknown }).action === "changeRole",
  );
}

export function freshRoleSignInUrl(webBase: string, key?: string): string {
  return freshSignInUrl(
    webBase,
    key !== undefined ? { resumeKey: key } : undefined,
  );
}
