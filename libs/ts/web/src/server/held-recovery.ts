import "server-only";

import { createHash } from "node:crypto";

import {
  cookieChange,
  cookieMaxAge,
  recoveryCookie,
  type CookieChange,
  type SessionCookies,
} from "./session-cookie";

// Under these names no page or API call takes a recovery link's session for a sign-in.
const prefix = "__Host-lorebay-held.";
// What is held serves only the link that opened it, until that link's proof ends.
const linkCookie = "__Host-lorebay-held-link";

const digest = (code: string) =>
  createHash("sha256").update(code).digest("base64url");

/** Copies what a used recovery link wrote, to last as long as its proof. */
export function holdRecovery(
  code: string,
  opened: readonly CookieChange[],
): CookieChange[] {
  const maxAge = opened.find(({ name }) => name === recoveryCookie)?.maxAge;
  if (!maxAge || maxAge < 0) return [];
  const until = Date.now() + maxAge * 1000;
  return [
    cookieChange(linkCookie, `${digest(code)}.${String(until)}`, maxAge),
    ...opened
      .filter((cookie) => cookie.maxAge > 0)
      .map(({ name, value }) => cookieChange(prefix + name, value, maxAge)),
  ];
}

/** The cookies an earlier press held for this link, under their own names again. */
export function heldRecovery(
  cookies: SessionCookies,
  code: string,
): CookieChange[] | undefined {
  const [link, until] = (cookies[linkCookie] ?? "").split(".");
  const left = Math.floor((Number(until) - Date.now()) / 1000);
  if (link !== digest(code) || !(left > 0)) return;
  return Object.entries(cookies)
    .filter(([name]) => name.startsWith(prefix))
    .map(([held, value]) => {
      const name = held.slice(prefix.length);
      // Nothing extends the proof's end.
      const maxAge = name === recoveryCookie ? left : cookieMaxAge;
      return cookieChange(name, value, maxAge);
    });
}

export function forgetRecovery(cookies: SessionCookies): CookieChange[] {
  return Object.keys(cookies)
    .filter((name) => name === linkCookie || name.startsWith(prefix))
    .map((name) => cookieChange(name, "", 0));
}

type RememberedRecoveryAccount = {
  account?: { email: string; accountId?: string };
};

// An action and the page render after it share request headers; a fresh load has its own.
const actionAccounts = new WeakMap<object, RememberedRecoveryAccount>();

/** Records the expected account for the page render that follows a recovery action. */
export function rememberRecoveryAccount(
  requestHeaders: object,
  account?: { email: string; accountId?: string },
) {
  actionAccounts.set(requestHeaders, { account });
}

/** Reads the expected account handed over by the recovery action in this request. */
export function readRememberedRecoveryAccount(requestHeaders: object) {
  return actionAccounts.get(requestHeaders);
}
