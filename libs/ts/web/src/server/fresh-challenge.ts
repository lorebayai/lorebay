import "server-only";

import { z } from "zod";

import { WebApiError } from "./caller";
import { cookieChange, type SessionCookies } from "./session-cookie";

const name = "__Host-lorebay-fresh";
const passwordResumePrefix = "__Host-lorebay-password-resume.";
const returnName = "__Host-lorebay-fresh-next";
const lifetime = 600;
const passwordResumeSchema = z.object({
  viewerId: z.string().min(1),
  key: z.uuidv7(),
  made: z.number(),
});

function passwordResumeCookieName(key: string): string | undefined {
  return z.uuidv7().safeParse(key).success
    ? `${passwordResumePrefix}${key}`
    : undefined;
}

/** Carries a fresh sign-in refusal to Sign in on a redirect response. */
export function freshChallengeCookie(error: unknown) {
  if (
    error instanceof WebApiError &&
    error.kind === "problem" &&
    error.code === "session.fresh_sign_in_required" &&
    error.challenge
  ) {
    return cookieChange(name, error.challenge, lifetime);
  }
}

/** Reads the challenge for the attempt. A successful sign-in expires it. */
export function takeFreshChallenge(
  cookies: SessionCookies,
): string | undefined {
  return cookies[name] || undefined;
}

export function clearFreshChallenge() {
  return cookieChange(name, "", 0);
}

const freshReturn = (viewerId: string, next: string) =>
  JSON.stringify([viewerId, next]);

/**
 * Keeps who is signing in again and where to, since a provider or second-step return can't say it was
 * fresh. Without them it expires the cookie.
 */
export function freshReturnCookie(kept?: { viewerId: string; next: string }) {
  return kept
    ? cookieChange(returnName, freshReturn(kept.viewerId, kept.next), lifetime)
    : cookieChange(returnName, "", 0);
}

export function isFreshReturn(
  cookies: SessionCookies,
  viewerId: string,
  next: string,
): boolean {
  return cookies[returnName] === freshReturn(viewerId, next);
}

/** Binds one Settings password return key to its outgoing account and start time. */
export function passwordResumeCookie(
  viewerId: string,
  key: string,
  made = Date.now(),
) {
  const cookieName = passwordResumeCookieName(key);
  if (!cookieName) return undefined;
  const value = Buffer.from(
    JSON.stringify({ viewerId, key, made }),
    "utf8",
  ).toString("base64url");
  return cookieChange(cookieName, value, lifetime);
}

export function readPasswordResume(
  cookies: SessionCookies,
  key: string,
  nowMs = Date.now(),
): { viewerId: string; key: string; made: number } | undefined {
  const cookieName = passwordResumeCookieName(key);
  const raw = cookieName ? cookies[cookieName] : undefined;
  if (!raw) return undefined;
  try {
    const parsed = passwordResumeSchema.safeParse(
      JSON.parse(Buffer.from(raw, "base64url").toString("utf8")),
    );
    if (
      !parsed.success ||
      parsed.data.key !== key ||
      nowMs - parsed.data.made >= lifetime * 1000
    ) {
      return undefined;
    }
    return parsed.data;
  } catch {
    return undefined;
  }
}

export function clearPasswordResume(key: string) {
  const cookieName = passwordResumeCookieName(key);
  return cookieName ? cookieChange(cookieName, "", 0) : undefined;
}
