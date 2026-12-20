import "server-only";

import { WebApiError } from "./caller";
import { cookieChange, type SessionCookies } from "./session-cookie";

const name = "__Host-lorebay-fresh";
const lifetime = 600;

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
