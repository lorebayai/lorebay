import "server-only";

import { z } from "zod";

import { WebApiError } from "./caller";
import { cookieChange, type SessionCookies } from "./session-cookie";

const name = "__Host-lorebay-fresh";
const passwordResumeName = "__Host-lorebay-password-resume";
const lifetime = 600;
const passwordResumeSchema = z.object({
  viewerId: z.string().min(1),
  key: z.uuidv7(),
  made: z.number(),
});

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

/** Binds a Settings password return key to the outgoing account and start time. */
export function passwordResumeCookie(
  viewerId: string,
  key: string,
  made = Date.now(),
) {
  const value = Buffer.from(
    JSON.stringify({ viewerId, key, made }),
    "utf8",
  ).toString("base64url");
  return cookieChange(passwordResumeName, value, lifetime);
}

export function readPasswordResume(
  cookies: SessionCookies,
  nowMs = Date.now(),
): { viewerId: string; key: string; made: number } | undefined {
  const raw = cookies[passwordResumeName];
  if (!raw) return undefined;
  try {
    const parsed = passwordResumeSchema.safeParse(
      JSON.parse(Buffer.from(raw, "base64url").toString("utf8")),
    );
    if (!parsed.success || nowMs - parsed.data.made >= lifetime * 1000) {
      return undefined;
    }
    return parsed.data;
  } catch {
    return undefined;
  }
}

export function clearPasswordResume() {
  return cookieChange(passwordResumeName, "", 0);
}
