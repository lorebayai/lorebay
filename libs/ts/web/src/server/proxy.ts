import "server-only";

import { randomBytes } from "node:crypto";
import { NextResponse, type NextRequest } from "next/server";

import { checkHost, type Bases, type Host } from "../host";
import { isReserved, matchRoute, routes } from "../routes";
import { addressHeader, namespaceHeader, webAddress } from "./address";
import { getConfig } from "./config";
import {
  sessionCookie,
  type CookieChanges,
  type SessionCookies,
  type SessionRefresh,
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
  return [
    "default-src 'self'",
    `script-src 'self' 'nonce-${nonce}' 'strict-dynamic'${development ? " 'unsafe-eval'" : ""}`,
    "style-src 'self' 'unsafe-inline'",
    `img-src 'self' data: blob:${previews}`,
    `media-src 'self'${previews}`,
    "font-src 'self'",
    `connect-src 'self'${development ? " ws:" : ""}`,
    `frame-src ${frame}`,
    "frame-ancestors 'none'",
    "form-action 'self'",
    "base-uri 'none'",
    "object-src 'none'",
  ].join("; ");
}

function sessionIdentity(cookies: SessionCookies): string | undefined {
  const whole = cookies[sessionCookie];
  if (whole !== undefined) return `whole:${whole}`;

  const prefix = `${sessionCookie}.`;
  const chunks = Object.entries(cookies)
    .filter(
      ([name]) =>
        name.startsWith(prefix) && /^\d+$/.test(name.slice(prefix.length)),
    )
    .sort(
      ([a], [b]) =>
        Number(a.slice(prefix.length)) - Number(b.slice(prefix.length)),
    );
  return chunks.length
    ? `chunks:${new URLSearchParams(chunks).toString()}`
    : undefined;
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

  const key = sessionIdentity(cookies) ?? `access_token:${session.accessToken}`;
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

function namespaceFor(path: string, query: URLSearchParams): string | null {
  const match = matchRoute(path);
  const template = match ? routes[match.id].path.split("/")[1] : undefined;
  const first = path.split("/")[1];
  if (first && !isReserved(first) && (!template || template.startsWith("["))) {
    return match?.params.namespace ?? first;
  }
  return query.get("namespace");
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
    const namespace = namespaceFor(path, query);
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
    const policy = nonce
      ? documentPolicy(host.bases, nonce, getConfig().development)
      : undefined;
    const changes = await refreshChanges(host, request);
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
    if (namespace) headers.set(namespaceHeader, namespace);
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
