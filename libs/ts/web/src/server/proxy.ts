import "server-only";

import { randomBytes } from "node:crypto";
import { NextResponse, type NextRequest } from "next/server";

import { releasedSurfaces } from "../api/discovery";
import { checkHost, type Bases, type Host } from "../host";
import { isReleased } from "../release";
import { matchRoute } from "../routes";
import { namespaceCandidate } from "../routes/namespace";
import { addressHeader, namespaceHeader, webAddress } from "./address";
import { readProxyDiscovery } from "./caller";
import { getConfig } from "./config";
import {
  sessionCookie,
  type CookieChanges,
  type SessionCookies,
  type SessionRefresh,
  type SessionState,
  type WebSession,
} from "./session-cookie";

const cspHeader = "Content-Security-Policy";
const nonceHeader = "x-nonce";
const staticPaths = new Set([
  "/favicon.ico",
  "/email/lorebay-lockup-light.png",
]);
const refreshes = new WeakMap<
  WebSession,
  Map<string, Promise<SessionRefresh>>
>();

function documentPolicy(
  bases: Bases,
  nonce: string,
  development: boolean,
  provider?: string,
): string {
  const previewBase = bases.previews ? new URL(bases.previews) : undefined;
  const previewSource = previewBase
    ? previewBase.origin +
      (previewBase.pathname === "/"
        ? ""
        : `${previewBase.pathname.replace(/\/+$/, "")}/`)
    : undefined;
  const previews = previewSource ? ` ${previewSource}` : "";
  const frame = previewSource ?? webAddress(bases, "/previews/").href;
  const hcaptcha =
    provider === "hcaptcha"
      ? " https://hcaptcha.com https://*.hcaptcha.com"
      : "";
  const check =
    provider === "turnstile" ? " https://challenges.cloudflare.com" : hcaptcha;
  return [
    "default-src 'self'",
    `script-src 'self' 'nonce-${nonce}' 'strict-dynamic'${development ? " 'unsafe-eval'" : ""}${check}`,
    `style-src 'self' 'unsafe-inline'${hcaptcha}`,
    `img-src 'self' data: blob:${previews}`,
    `media-src 'self'${previews}`,
    "font-src 'self'",
    `connect-src 'self'${development ? " ws:" : ""}${check}`,
    `frame-src ${frame}${check}`,
    "frame-ancestors 'none'",
    "form-action 'self'",
    "base-uri 'none'",
    "object-src 'none'",
  ].join("; ");
}

function sessionIdentity(
  session: Extract<SessionState, { kind: "signed_in" }>,
  cookies: SessionCookies,
): string {
  const prefix = `${sessionCookie}.`;
  const sharedCookies = Object.entries(cookies)
    .filter(
      ([name]) =>
        name === sessionCookie ||
        (name.startsWith(prefix) && /^\d+$/.test(name.slice(prefix.length))),
    )
    .sort(([left], [right]) => left.localeCompare(right));
  return [session.userId, session.accessToken, ...sharedCookies.flat()]
    .map((part) => `${String(part.length)}:${part}`)
    .join("");
}

function refresh(
  key: string,
  adapter: WebSession,
  cookies: SessionCookies,
): Promise<SessionRefresh> {
  let inFlight = refreshes.get(adapter);
  if (!inFlight) {
    inFlight = new Map();
    refreshes.set(adapter, inFlight);
  }
  const pending = inFlight.get(key);
  if (pending) return pending;

  const running = Promise.resolve()
    .then(() => adapter.refresh(cookies))
    .finally(() => inFlight.delete(key));
  inFlight.set(key, running);
  return running;
}

async function refreshChanges(
  host: Host,
  request: NextRequest,
): Promise<CookieChanges | undefined> {
  const cookies = Object.fromEntries(
    request.cookies.getAll().map(({ name, value }) => [name, value]),
  );
  const session = await host.session.read(cookies);
  if (
    session.kind !== "signed_in" ||
    session.expiresAt.getTime() - Date.now() >= 90_000
  ) {
    return undefined;
  }

  const key = sessionIdentity(session, cookies);
  const result = await refresh(key, host.session, cookies);
  return result.kind === "refreshed" ? result.changes : undefined;
}

function pathnameAtBase(
  request: NextRequest,
  bases: Bases,
): { path: string; prefix: string } {
  const { pathname, basePath } = request.nextUrl;
  if (basePath) return { path: pathname, prefix: basePath };

  const prefix = new URL(bases.web).pathname.replace(/\/+$/, "");
  if (prefix && pathname === prefix) return { path: "/", prefix };
  return prefix && pathname.startsWith(`${prefix}/`)
    ? { path: pathname.slice(prefix.length), prefix }
    : { path: pathname, prefix: "" };
}

async function documentChallenge(
  path: string,
  query: URLSearchParams,
  headers: Headers,
) {
  const route = matchRoute(path)?.id;
  if (
    route !== "sign_in" &&
    route !== "sign_up" &&
    route !== "setup_link" &&
    route !== "forgot_password"
  )
    return;
  if (route === "setup_link" && !query.has("code")) return;
  const discovery = await readProxyDiscovery(headers).catch(() => undefined);
  if (!discovery?.capabilities.bot_check) return;
  const { capabilities } = discovery;
  const released = releasedSurfaces(discovery);
  if (route === "sign_in")
    return isReleased("sign_in", released) &&
      capabilities.sign_in_methods.password
      ? capabilities.bot_check?.provider
      : undefined;
  if (route === "forgot_password")
    return isReleased("recovery", released)
      ? capabilities.bot_check?.provider
      : undefined;
  const policy = capabilities.sign_up;
  const canStart =
    capabilities.flow_modes.sign_up === "hosted" ||
    capabilities.sign_in_methods.password;
  if (
    canStart &&
    isReleased(route === "setup_link" ? "sign_in" : "sign_up", released) &&
    policy &&
    policy !== "closed" &&
    (route === "setup_link" || policy !== "invite_only")
  )
    return capabilities.bot_check?.provider;
}

/** Applies request context, the document policy and any refresh cookie changes. */
export function createProxy(
  host: Host,
): (request: NextRequest) => Promise<NextResponse> {
  checkHost(host);

  return async (request) => {
    const { path, prefix } = pathnameAtBase(request, host.bases);
    const query = new URLSearchParams(
      Array.from(request.nextUrl.searchParams).filter(
        ([name]) => name !== "_rsc",
      ),
    );
    const namespace = namespaceCandidate(path, query);
    const search = query.toString();

    const documentPath = path.replace(/\/$/, "");
    const isDocument =
      !path.startsWith("/web/") &&
      documentPath !== "/web" &&
      documentPath !== "/auth/callback" &&
      !path.startsWith("/_next/") &&
      !staticPaths.has(documentPath) &&
      !request.headers.has("rsc") &&
      !request.headers.has("next-action");

    const nonce = isDocument ? randomBytes(16).toString("base64") : undefined;
    const [provider, changes] = await Promise.all([
      nonce
        ? documentChallenge(documentPath, query, request.headers)
        : undefined,
      refreshChanges(host, request),
    ]);
    const policy = nonce
      ? documentPolicy(host.bases, nonce, getConfig().development, provider)
      : undefined;
    for (const change of changes?.cookies ?? []) {
      if (change.maxAge === 0) request.cookies.delete(change.name);
      else request.cookies.set(change.name, change.value);
    }

    const headers = new Headers(request.headers);
    for (const name of [
      nonceHeader,
      cspHeader,
      namespaceHeader,
      addressHeader,
    ]) {
      headers.delete(name);
    }
    headers.set(addressHeader, `${prefix}${path}${search ? `?${search}` : ""}`);
    if (namespace !== null)
      headers.set(namespaceHeader, encodeURIComponent(namespace));
    if (nonce && policy) {
      headers.set(nonceHeader, nonce);
      headers.set(cspHeader, policy);
    }

    const response = NextResponse.next({ request: { headers } });
    if (changes) {
      for (const [name, value] of Object.entries(changes.headers)) {
        response.headers.set(name, value);
      }
      for (const change of changes.cookies) response.cookies.set(change);
      response.headers.set("Cache-Control", "private, no-store");
    }
    response.headers.delete(cspHeader);
    if (policy) response.headers.set(cspHeader, policy);
    return response;
  };
}
