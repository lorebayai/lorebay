"use client";

import type { RoleChange } from "../../host";
import { routePath } from "../../routes";

const roleResumePrefix = "lorebay:role-resume:";
const roleResumeMaxAgeMs = 10 * 60 * 1000;

export type RoleResumeEntry = {
  readonly kind: "core" | "host";
  readonly key: string;
  readonly viewerId: string;
  readonly namespaceId: string;
  readonly personId: string;
  readonly role: string;
  readonly from: string;
  readonly confirm: boolean;
  readonly preview?: string;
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

function isValidEntry(
  raw: unknown,
  expectedKey: string,
  nowMs: number,
): raw is RoleResumeEntry {
  if (typeof raw !== "object" || raw === null) return false;
  const entry = raw as Partial<RoleResumeEntry>;
  return (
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
    typeof entry.made === "number" &&
    nowMs - entry.made < roleResumeMaxAgeMs
  );
}

export function pruneRoleResumes(nowMs = Date.now()) {
  try {
    const expired: string[] = [];
    for (let i = 0; i < window.sessionStorage.length; i += 1) {
      const storageKey = window.sessionStorage.key(i);
      if (!storageKey?.startsWith(roleResumePrefix)) continue;
      const raw = window.sessionStorage.getItem(storageKey);
      const parsed: unknown = raw ? JSON.parse(raw) : null;
      const key = storageKey.slice(roleResumePrefix.length);
      if (!isValidEntry(parsed, key, nowMs)) expired.push(storageKey);
    }
    for (const key of expired) window.sessionStorage.removeItem(key);
  } catch {
    // Ignore storage failures.
  }
}

export function saveRoleResume(entry: RoleResumeEntry): boolean {
  try {
    window.sessionStorage.setItem(
      roleResumePrefix + entry.key,
      JSON.stringify(entry),
    );
    return true;
  } catch {
    return false;
  }
}

export function readRoleResume(
  key: string,
  nowMs = Date.now(),
): RoleResumeEntry | null {
  try {
    const raw = window.sessionStorage.getItem(roleResumePrefix + key);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!isValidEntry(parsed, key, nowMs)) {
      window.sessionStorage.removeItem(roleResumePrefix + key);
      return null;
    }
    return parsed;
  } catch {
    try {
      window.sessionStorage.removeItem(roleResumePrefix + key);
    } catch {
      // Ignore storage failures.
    }
    return null;
  }
}

export function dropRoleResume(key: string) {
  try {
    window.sessionStorage.removeItem(roleResumePrefix + key);
  } catch {
    // Ignore storage failures.
  }
}

export function clearRoleResumes() {
  try {
    const keys: string[] = [];
    for (let i = 0; i < window.sessionStorage.length; i += 1) {
      const storageKey = window.sessionStorage.key(i);
      if (storageKey?.startsWith(roleResumePrefix)) {
        keys.push(storageKey.slice(roleResumePrefix.length));
      }
    }
    for (const key of keys) {
      window.sessionStorage.removeItem(roleResumePrefix + key);
      if (new URL(window.location.href).searchParams.get("resume") === key) {
        stripResumeParam();
      }
    }
  } catch {
    // Ignore storage failures.
  }
}

export function stripResumeParam() {
  const url = new URL(window.location.href);
  if (!url.searchParams.has("resume")) return;
  url.searchParams.delete("resume");
  window.history.replaceState(
    null,
    "",
    `${url.pathname}${url.search}${url.hash}`,
  );
}

export function freshRoleSignInUrl(webBase: string, key: string): string {
  const returnUrl = new URL(window.location.href);
  returnUrl.searchParams.set("resume", key);
  const signIn = new URL(webBase.replace(/\/+$/u, "") + routePath("sign_in"));
  signIn.searchParams.set("fresh", "1");
  signIn.searchParams.set("next", `${returnUrl.pathname}${returnUrl.search}`);
  return signIn.href;
}
