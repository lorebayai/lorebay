"use client";

import { routePath } from "../routes";
import type { FreshSignInStep } from "./fresh-sign-in-steps";

export const resumePrefix = "lorebay:fresh-resume:";
export const resumeMaxAgeMs = 10 * 60 * 1000;

export type ResumeEntryBase = {
  readonly action: string;
  readonly key: string;
  readonly made: number;
};

function isExpired(made: unknown, nowMs: number): boolean {
  return (
    typeof made !== "number" ||
    !Number.isFinite(made) ||
    nowMs - made >= resumeMaxAgeMs
  );
}

/** Removes corrupt or expired resume entries from session storage. */
export function pruneResumes(nowMs = Date.now()) {
  try {
    const expired: string[] = [];
    for (let i = 0; i < window.sessionStorage.length; i += 1) {
      const storageKey = window.sessionStorage.key(i);
      if (!storageKey?.startsWith(resumePrefix)) continue;
      const raw = window.sessionStorage.getItem(storageKey);
      let parsed: { made?: unknown } | null = null;
      try {
        parsed = raw ? (JSON.parse(raw) as { made?: unknown }) : null;
      } catch {
        parsed = null;
      }
      if (
        !parsed ||
        typeof parsed !== "object" ||
        isExpired(parsed.made, nowMs)
      ) {
        expired.push(storageKey);
      }
    }
    for (const key of expired) window.sessionStorage.removeItem(key);
  } catch {
    // Ignore storage failures.
  }
}

export function saveResume(entry: ResumeEntryBase): boolean {
  try {
    window.sessionStorage.setItem(
      resumePrefix + entry.key,
      JSON.stringify(entry),
    );
    return true;
  } catch {
    return false;
  }
}

export function readResume<T extends ResumeEntryBase>(
  key: string,
  validate: (raw: unknown, expectedKey: string) => raw is T,
  nowMs = Date.now(),
): T | null {
  try {
    const raw = window.sessionStorage.getItem(resumePrefix + key);
    if (!raw) return null;
    const parsed: unknown = JSON.parse(raw);
    if (!validate(parsed, key) || isExpired(parsed.made, nowMs)) {
      window.sessionStorage.removeItem(resumePrefix + key);
      return null;
    }
    return parsed;
  } catch {
    try {
      window.sessionStorage.removeItem(resumePrefix + key);
    } catch {
      // Ignore storage failures.
    }
    return null;
  }
}

export function dropResume(key: string) {
  try {
    window.sessionStorage.removeItem(resumePrefix + key);
  } catch {
    // Ignore storage failures.
  }
}

export function clearResumesWhere(match: (raw: unknown) => boolean) {
  try {
    const keys: string[] = [];
    for (let i = 0; i < window.sessionStorage.length; i += 1) {
      const storageKey = window.sessionStorage.key(i);
      if (!storageKey?.startsWith(resumePrefix)) continue;
      const raw = window.sessionStorage.getItem(storageKey);
      try {
        if (raw && match(JSON.parse(raw))) {
          keys.push(storageKey.slice(resumePrefix.length));
        }
      } catch {
        // Leave unrelated unreadable entries to pruneResumes.
      }
    }
    const current = new URL(window.location.href).searchParams.get("resume");
    for (const key of keys) {
      window.sessionStorage.removeItem(resumePrefix + key);
      if (current === key) stripResumeParam();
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

export function freshSignInUrl(
  webBase: string,
  options?: { resumeKey?: string; purpose?: FreshSignInStep },
): string {
  const returnUrl = new URL(window.location.href);
  if (options?.resumeKey !== undefined) {
    returnUrl.searchParams.set("resume", options.resumeKey);
  } else {
    returnUrl.searchParams.delete("resume");
  }
  const signIn = new URL(webBase.replace(/\/+$/u, "") + routePath("sign_in"));
  signIn.searchParams.set("fresh", "1");
  if (options?.purpose) signIn.searchParams.set("for", options.purpose);
  signIn.searchParams.set("next", `${returnUrl.pathname}${returnUrl.search}`);
  return signIn.href;
}
