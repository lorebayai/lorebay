import "server-only";

import {
  deviceCookie,
  sessionCookie,
  recoveryCookie,
  tenantCookie,
  type SessionCookies,
  type WebSession,
} from "../session-cookie";
import {
  check,
  checkClears,
  checkSessionWrites,
  isSessionCookie,
  type ConformanceCase,
} from "./cases";

/** Supplies independent browser sessions to the journeys checking a session adapter. */
export interface WebSessionHarness {
  adapter: WebSession;
  /** Gives a currently valid session stored in numbered chunks. */
  signedIn(): Promise<SessionCookies>;
  expiring(): Promise<SessionCookies>;
  ended(): Promise<SessionCookies>;
}

async function refresh(adapter: WebSession, cookies: SessionCookies) {
  const result = await adapter.refresh(cookies);
  check(
    result.kind === "refreshed",
    "An expiring session needs a fresh token.",
  );
  return result;
}

function splitSessionChunks(value: string, count: number): SessionCookies {
  check(
    value.length >= count,
    "The session fixture needs enough bytes to span every required chunk.",
  );
  const chunks: Record<string, string> = {};
  for (let index = 0; index < count; index++) {
    const start = Math.floor((index * value.length) / count);
    const end = Math.floor(((index + 1) * value.length) / count);
    chunks[`${sessionCookie}.${String(index)}`] = value.slice(start, end);
  }
  return chunks;
}

/** Checks session reads, renewal, browser cookie attributes and expiry. */
export function webSessionCases(
  h: WebSessionHarness,
): readonly ConformanceCase[] {
  return [
    {
      name: "reads a signed-out browser",
      async run() {
        const state = await h.adapter.read({});
        check(
          state.kind === "signed_out",
          "A browser without cookies has no session.",
        );
      },
    },
    {
      name: "reads a signed-in session",
      async run() {
        const state = await h.adapter.read(await h.signedIn());
        check(
          state.kind === "signed_in",
          "Session cookies identify a signed-in browser.",
        );
        check(
          state.accessToken.length > 0,
          "An authenticated call needs an access token.",
        );
        check(
          state.expiresAt.getTime() > Date.now(),
          "An expired token cannot authorize a call.",
        );
        check(
          state.userId.length > 0,
          "The session identifies the signed-in person.",
        );
      },
    },
    {
      name: "renews an expiring session",
      async run() {
        const result = await refresh(h.adapter, await h.expiring());
        check(
          result.state.expiresAt.getTime() >= Date.now() + 90_000,
          "The renewed token needs time to authorize the next request.",
        );
      },
    },
    {
      name: "writes the shared cookies on renewal",
      async run() {
        const { changes } = await refresh(h.adapter, await h.expiring());
        checkSessionWrites(changes.cookies);
      },
    },
    {
      name: "sets private, non-storable cache controls on renewal",
      async run() {
        const { changes } = await refresh(h.adapter, await h.expiring());
        const directives = Object.entries(changes.headers)
          .filter(([name]) => name.toLowerCase() === "cache-control")
          .flatMap(([, value]) => value.toLowerCase().split(","))
          .map((directive) => directive.trim());
        check(
          directives.includes("private") && directives.includes("no-store"),
          "A cache must never replay one person's renewed session to another.",
        );
      },
    },
    {
      name: "refuses renewal of an ended session",
      async run() {
        const result = await h.adapter.refresh(await h.ended());
        check(
          result.kind === "refused",
          "Renewal must never revive an ended session.",
        );
      },
    },
    {
      name: "expires all session cookies and keeps the device",
      async run() {
        const signedIn = await h.signedIn();
        const signedInChunks = Object.entries(signedIn).filter(([name]) =>
          isSessionCookie(name),
        );
        check(
          !Object.hasOwn(signedIn, sessionCookie) && signedInChunks.length > 0,
          "The signed-in fixture must exercise numbered session chunks.",
        );
        const value = signedInChunks
          .toSorted(
            ([left], [right]) =>
              Number(left.slice(sessionCookie.length + 1)) -
              Number(right.slice(sessionCookie.length + 1)),
          )
          .map(([, chunk]) => chunk)
          .join("");
        const sevenChunks = splitSessionChunks(value, 7);
        const gappedChunks = Object.fromEntries(
          Object.entries(sevenChunks).filter(
            ([name]) =>
              name === `${sessionCookie}.0` || name === `${sessionCookie}.6`,
          ),
        );

        const ended = await h.ended();
        const expiring = await h.expiring();
        const renewed = await refresh(h.adapter, expiring);
        const liveRenewed = Object.fromEntries(
          renewed.changes.cookies
            .filter(({ maxAge }) => maxAge > 0)
            .map(({ name, value }) => [name, value]),
        );
        const withoutSession = {
          [deviceCookie]:
            signedIn[deviceCookie] ??
            "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8",
          [tenantCookie]: "00000000-0000-4000-8000-000000000001",
          [recoveryCookie]: "reference",
        };
        for (const cookies of [
          {
            ...withoutSession,
            ...signedIn,
            ...ended,
            ...expiring,
            ...liveRenewed,
          },
          { ...withoutSession, ...sevenChunks },
          { ...withoutSession, ...gappedChunks },
          withoutSession,
        ]) {
          const names = Object.keys(cookies).filter(isSessionCookie);
          checkClears(h.adapter.clear(cookies).cookies, [
            ...names,
            tenantCookie,
            recoveryCookie,
          ]);
        }
      },
    },
  ];
}
