import "server-only";

import { WebApiError } from "./caller";
import { cookieChange, type SessionCookies } from "./session-cookie";

const name = "__Host-lorebay-fresh";
const returnName = "__Host-lorebay-fresh-return";
const lifetime = 600;

export const requestLinkTokenPattern = /^[0-9a-hjkmnp-tv-z]{8}$/u;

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

/** Remembers the request link that started a fresh sign-in, for failed provider callbacks. */
export function freshReturnCookie(token: string) {
  if (requestLinkTokenPattern.test(token)) {
    return cookieChange(returnName, token, lifetime);
  }
}

/** Reads the challenge for the attempt. A successful sign-in expires it. */
export function takeFreshChallenge(
  cookies: SessionCookies,
): string | undefined {
  return cookies[name] || undefined;
}

/** Reads the validated request link token saved before a fresh sign-in. */
export function takeFreshReturn(cookies: SessionCookies): string | undefined {
  const token = cookies[returnName];
  return token && requestLinkTokenPattern.test(token) ? token : undefined;
}

export function clearFreshChallenge() {
  return cookieChange(name, "", 0);
}

export function clearFreshReturn() {
  return cookieChange(returnName, "", 0);
}
