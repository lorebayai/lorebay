import "server-only";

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
  | { readonly kind: "refused" }
  | { readonly kind: "unreachable" };

/** Reads and maintains the browser's session cookies. */
export interface WebSession {
  /** Reads the session without refreshing it. */
  read(cookies: SessionCookies): Promise<SessionState>;
  /** Renews the session and leaves cookies intact if the store is unreachable. */
  refresh(cookies: SessionCookies): Promise<SessionRefresh>;
  /** Supplies the response changes that expire the session cookies. */
  clear(): CookieChanges;
}

/** The cookie name and common prefix for session chunks and the OIDC verifier. */
export const sessionCookie = "__Host-lorebay-session";

/** The cookie name for the browser's device ID, which survives sign-out. */
export const deviceCookie = "__Host-lorebay-device";

/** The cookie name for the namespace ID of the last namespace page the browser drew. */
export const tenantCookie = "__Host-lorebay-tenant";

/** Cookie lifetime in seconds. */
export const cookieMaxAge = 400 * 24 * 60 * 60;
