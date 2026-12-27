// eslint-disable-next-line @typescript-eslint/triple-slash-reference -- Expose the ambient @host declaration to consumers of @lorebay/web.
/// <reference path="../host-module.d.ts" />
import "server-only";

import { z } from "zod";

import type { Endpoint } from "../api/endpoint";
import { WebApiError, writeProxy } from "./caller";

/** The browser's cookies as seen by a session adapter. */
export type SessionCookies = Readonly<Record<string, string>>;

/** One host-only cookie to write, with its max age in seconds. */
export interface CookieChange {
  readonly name: string;
  readonly value: string;
  readonly maxAge: number;
  readonly httpOnly: true;
  readonly secure: true;
  readonly sameSite: "lax";
  readonly path: "/";
}

/** Cookie writes and response headers to apply together. */
export interface CookieChanges {
  readonly cookies: readonly CookieChange[];
  readonly headers: Readonly<Record<string, string>>;
}

/** The state an adapter reads from the browser's cookies without refreshing. */
export type SessionState =
  | { readonly kind: "signed_out" }
  | {
      readonly kind: "signed_in";
      readonly accessToken: string;
      readonly expiresAt: Date;
      readonly userId: string;
    }
  | { readonly kind: "unreachable" };

/** A refreshed session with response changes, a refusal, or an unreachable store. */
export type SessionRefresh =
  | {
      readonly kind: "refreshed";
      readonly changes: CookieChanges;
      readonly state: Extract<SessionState, { kind: "signed_in" }>;
    }
  | { readonly kind: "refused"; readonly reason?: "account_deleted" }
  | { readonly kind: "unreachable" };

/** Reads and maintains the browser's session cookies. */
export interface WebSession {
  /** Reads the session without refreshing it. */
  read(cookies: SessionCookies): Promise<SessionState>;
  /**
   * Renews the session and leaves cookies intact if the store is unreachable.
   * `headers` are the browser's own; resolve its address only through `clientAddress`.
   */
  refresh(cookies: SessionCookies, headers: Headers): Promise<SessionRefresh>;
  /** Expires the session, tenant and recovery cookies observed on the request. */
  clear(cookies: SessionCookies): CookieChanges;
}

/** The cookie name and common prefix for session chunks and the OIDC verifier. */
export const sessionCookie = "__Host-lorebay-session";

/** The cookie name for the browser's device ID, which survives sign-out. */
export const deviceCookie = "__Host-lorebay-device";

/** The cookie name for the namespace ID of the last namespace page the browser drew. */
export const tenantCookie = "__Host-lorebay-tenant";

/** The cookie that holds the reference a confirmed recovery link gave this session. */
export const recoveryCookie = "__Host-lorebay-recovery";

/** Cookie lifetime in seconds. */
export const cookieMaxAge = 400 * 24 * 60 * 60;

const maxChunkLength = 3800;
const maxSessionChunks = 5;
const sessionPrefix = `${sessionCookie}.`;

const sessionPayloadSchema = z.object({
  accessToken: z.string().min(1),
  refreshToken: z.string().min(1),
  expiresAt: z.number(),
});
const jwtSubjectSchema = z.object({ sub: z.string().min(1) });

const refreshSession = {
  method: "POST",
  path: "/v1/me/sessions/refresh",
  input: z.object({ refresh_token: z.string() }),
  answer: z.object({
    access_token: z.string(),
    refresh_token: z.string(),
    token_type: z.string(),
    expires_in: z.number().int().positive(),
  }),
  surface: "sign_in",
  caller: "signed_out",
} as const satisfies Endpoint<z.ZodType, z.ZodType>;

export function cookieChange(
  name: string,
  value: string,
  maxAge: number,
): CookieChange {
  return {
    name,
    value,
    maxAge,
    httpOnly: true,
    secure: true,
    sameSite: "lax",
    path: "/",
  };
}

function numberedChunkIndex(name: string): number | null {
  if (!name.startsWith(sessionPrefix)) return null;
  const suffix = name.slice(sessionPrefix.length);
  return /^\d+$/u.test(suffix) ? Number(suffix) : null;
}

/** Matches the unchunked session cookie or a numbered session chunk. */
export function isSessionCookie(name: string): boolean {
  return name === sessionCookie || numberedChunkIndex(name) !== null;
}

function decodeBase64UrlJson(encoded: string): unknown {
  if (!/^[A-Za-z0-9_-]+$/u.test(encoded)) return undefined;
  try {
    return JSON.parse(Buffer.from(encoded, "base64url").toString("utf8"));
  } catch {
    return undefined;
  }
}

function readAccessTokenSubject(accessToken: string): string | null {
  const parts = accessToken.split(".");
  if (parts.length !== 3 || !parts[1]) return null;
  const parsed = jwtSubjectSchema.safeParse(decodeBase64UrlJson(parts[1]));
  return parsed.success ? parsed.data.sub : null;
}

function readSessionValue(cookies: SessionCookies): string | null {
  if (Object.hasOwn(cookies, sessionCookie)) {
    return cookies[sessionCookie] ?? null;
  }
  const chunks = Object.entries(cookies)
    .flatMap(([name, value]) => {
      const index = numberedChunkIndex(name);
      return index === null ? [] : [[index, value] as const];
    })
    .sort(([left], [right]) => left - right);
  return chunks.length > 0 ? chunks.map(([, value]) => value).join("") : null;
}

function readStoredSession(cookies: SessionCookies) {
  const raw = readSessionValue(cookies);
  if (!raw) return null;
  const parsed = sessionPayloadSchema.safeParse(decodeBase64UrlJson(raw));
  if (!parsed.success) return null;
  const userId = readAccessTokenSubject(parsed.data.accessToken);
  if (!userId) return null;
  return {
    accessToken: parsed.data.accessToken,
    refreshToken: parsed.data.refreshToken,
    expiresAt: new Date(parsed.data.expiresAt),
    userId,
  };
}

/** Encodes a browser session into bounded numbered chunks and expires unused names. */
export function encodeSessionCookies(
  payload: z.input<typeof sessionPayloadSchema>,
  existingCookies?: SessionCookies,
): CookieChange[] | null {
  const encoded = Buffer.from(JSON.stringify(payload), "utf8").toString(
    "base64url",
  );
  const chunks: string[] = [];
  for (let offset = 0; offset < encoded.length; offset += maxChunkLength) {
    chunks.push(encoded.slice(offset, offset + maxChunkLength));
  }
  if (chunks.length === 0 || chunks.length > maxSessionChunks) return null;

  const changes: CookieChange[] = chunks.map((value, index) =>
    cookieChange(`${sessionPrefix}${String(index)}`, value, cookieMaxAge),
  );
  const expired = new Set<string>([sessionCookie]);
  for (let index = chunks.length; index < maxSessionChunks; index++) {
    expired.add(`${sessionPrefix}${String(index)}`);
  }
  if (existingCookies) {
    for (const name of Object.keys(existingCookies)) {
      const index = numberedChunkIndex(name);
      if (
        index !== null &&
        (index >= chunks.length || name !== `${sessionPrefix}${String(index)}`)
      )
        expired.add(name);
    }
  }
  for (const name of expired) changes.push(cookieChange(name, "", 0));
  return changes;
}

/** Expires the unchunked cookie, every chunk through the ceiling, observed chunks, tenant and recovery. */
export function clearSessionCookies(
  existingCookies?: SessionCookies,
): CookieChange[] {
  const names = new Set<string>([sessionCookie]);
  for (let index = 0; index < maxSessionChunks; index++) {
    names.add(`${sessionPrefix}${String(index)}`);
  }
  if (existingCookies) {
    for (const name of Object.keys(existingCookies)) {
      if (numberedChunkIndex(name) !== null) names.add(name);
    }
  }
  names.add(tenantCookie);
  names.add(recoveryCookie);
  return Array.from(names, (name) => cookieChange(name, "", 0));
}

/** Cookie-backed session adapter for self-hosted `lorebayd` deployments. */
export const ossSession: WebSession = {
  read(cookies) {
    const session = readStoredSession(cookies);
    if (!session) return Promise.resolve({ kind: "signed_out" });
    return Promise.resolve({
      kind: "signed_in",
      accessToken: session.accessToken,
      expiresAt: session.expiresAt,
      userId: session.userId,
    });
  },
  async refresh(cookies, headers) {
    const session = readStoredSession(cookies);
    if (!session) return { kind: "refused" };

    let answer;
    try {
      answer = await writeProxy(
        refreshSession,
        { refresh_token: session.refreshToken },
        { headers, device: cookies[deviceCookie] },
        null,
      );
    } catch (error) {
      if (
        error instanceof WebApiError &&
        error.kind === "problem" &&
        (error.status === 401 || error.status === 400 || error.status === 422)
      ) {
        return error.code === "caller.account_deleted"
          ? { kind: "refused", reason: "account_deleted" }
          : { kind: "refused" };
      }
      return { kind: "unreachable" };
    }

    const expiresAt = Date.now() + answer.expires_in * 1000;
    const userId = readAccessTokenSubject(answer.access_token);
    const writes = encodeSessionCookies(
      {
        accessToken: answer.access_token,
        refreshToken: answer.refresh_token,
        expiresAt,
      },
      cookies,
    );
    if (!userId || !writes) return { kind: "unreachable" };
    return {
      kind: "refreshed",
      changes: {
        cookies: writes,
        headers: {
          "Cache-Control": "private, no-store",
          Expires: "0",
          Pragma: "no-cache",
        },
      },
      state: {
        kind: "signed_in",
        accessToken: answer.access_token,
        expiresAt: new Date(expiresAt),
        userId,
      },
    };
  },
  clear(cookies) {
    return { cookies: clearSessionCookies(cookies), headers: {} };
  },
};
