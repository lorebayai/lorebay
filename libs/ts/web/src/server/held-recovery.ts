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
// What is held serves only the link that opened it.
const linkCookie = "__Host-lorebay-held-link";

const digest = (code: string) =>
  createHash("sha256").update(code).digest("base64url");

/** Copies what a used recovery link wrote, to last as long as its proof. */
export function holdRecovery(
  code: string,
  opened: readonly CookieChange[],
): CookieChange[] {
  const maxAge = opened.find(({ name }) => name === recoveryCookie)?.maxAge;
  if (!maxAge) return [];
  return [
    cookieChange(linkCookie, digest(code), maxAge),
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
  if (cookies[linkCookie] !== digest(code)) return;
  return Object.entries(cookies)
    .filter(([name]) => name.startsWith(prefix))
    .map(([name, value]) =>
      cookieChange(name.slice(prefix.length), value, cookieMaxAge),
    );
}

export function forgetRecovery(cookies: SessionCookies): CookieChange[] {
  return Object.keys(cookies)
    .filter((name) => name === linkCookie || name.startsWith(prefix))
    .map((name) => cookieChange(name, "", 0));
}
