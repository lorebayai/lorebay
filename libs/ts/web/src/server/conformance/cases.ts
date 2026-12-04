import "server-only";

import {
  cookieMaxAge,
  deviceCookie,
  sessionCookie,
  type CookieChange,
} from "../session-cookie";

/** A named case the journeys run against a host adapter. */
export interface ConformanceCase {
  readonly name: string;
  run(): Promise<void>;
}

/** Fails a case with its rationale when the condition is false. */
export function check(
  condition: boolean,
  rationale: string,
): asserts condition {
  if (!condition) throw new Error(rationale);
}

/** Matches the unchunked session cookie or a numbered session chunk. */
export function isSessionCookie(name: string): boolean {
  return (
    name === sessionCookie ||
    (name.startsWith(`${sessionCookie}.`) &&
      /^\d+$/.test(name.slice(sessionCookie.length + 1)))
  );
}

/** Recognizes host-only cookie attributes on writes and clears. */
export function hasCookieAttributes(
  cookie: Readonly<
    Record<"httpOnly" | "secure" | "sameSite" | "path", unknown>
  >,
): boolean {
  return (
    cookie.httpOnly === true &&
    cookie.secure === true &&
    cookie.sameSite === "lax" &&
    cookie.path === "/" &&
    (!("domain" in cookie) || cookie.domain === undefined)
  );
}

function checkCookieAttributes(cookie: CookieChange): void {
  check(
    hasCookieAttributes(cookie),
    "Cookie attributes keep credentials host-only and out of scripts.",
  );
}

/** Requires a live session write with the shared cookie names and lifetime. */
export function checkSessionWrites(cookies: readonly CookieChange[]): void {
  check(
    cookies.length > 0,
    "A new session needs a cookie to reach the browser.",
  );
  for (const cookie of cookies) {
    check(
      isSessionCookie(cookie.name),
      "A session uses the shared cookie names.",
    );
    checkCookieAttributes(cookie);
    check(
      cookie.maxAge === cookieMaxAge && cookie.value.length > 0,
      "The session cookie must carry the session for its full browser lifetime.",
    );
  }
}

/** Requires expiry of the base cookie and every observed name, preserving the device. */
export function checkClears(
  cookies: readonly CookieChange[],
  names: Iterable<string>,
): void {
  const cleared = new Set<string>();
  for (const cookie of cookies) {
    check(
      cookie.name !== deviceCookie,
      "The browser keeps its device identity.",
    );
    checkCookieAttributes(cookie);
    check(cookie.maxAge === 0, "The browser must expire the cleared cookie.");
    cleared.add(cookie.name);
  }

  for (const name of [sessionCookie, ...names]) {
    check(
      cleared.has(name),
      "Every session and required cookie must be cleared.",
    );
  }
}
