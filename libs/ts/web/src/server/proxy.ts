import "server-only";

import { randomBytes } from "node:crypto";
import { NextResponse, type NextRequest } from "next/server";

import { checkHost, type Bases, type Host } from "../host";
import { matchRoute } from "../routes";
import { namespaceCandidate } from "../routes/namespace";
import {
  accountDocumentHeaders,
  accountDocumentRoute,
  endedSetupLink,
  projectAccountDiscovery,
  projectSetupLink,
  readSetupCode,
  routeReleased,
  signUpOffered,
  writeAccountDocument,
  type AccountDocumentRoute,
} from "./account-document";
import { addressHeader, namespaceHeader, webAddress } from "./address";
import { readProxyDiscovery, readProxySetupLink, WebApiError } from "./caller";
import { getConfig } from "./config";
import {
  deviceCookie,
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
): Promise<{ session: SessionState["kind"]; changes?: CookieChanges }> {
  const cookies = Object.fromEntries(
    request.cookies.getAll().map(({ name, value }) => [name, value]),
  );
  const session = await host.session.read(cookies);
  if (
    session.kind !== "signed_in" ||
    session.expiresAt.getTime() - Date.now() >= 90_000
  ) {
    return { session: session.kind };
  }

  const key = sessionIdentity(session, cookies);
  const result = await refresh(key, host.session, cookies);
  return {
    session: result.kind === "unreachable" ? "unreachable" : session.kind,
    changes: result.kind === "refreshed" ? result.changes : undefined,
  };
}

function pathnameAtBase(
  request: NextRequest,
  prefix: string,
): { path: string; prefix: string } {
  const { pathname, basePath } = request.nextUrl;
  if (basePath) return { path: pathname, prefix: basePath };

  if (prefix && pathname === prefix) return { path: "/", prefix };
  return prefix && pathname.startsWith(`${prefix}/`)
    ? { path: pathname.slice(prefix.length), prefix }
    : { path: pathname, prefix: "" };
}

async function authDocument(
  route: AccountDocumentRoute,
  query: URLSearchParams,
  request: NextRequest,
  session: SessionState["kind"],
) {
  const discovery = projectAccountDiscovery(
    await readProxyDiscovery(request.headers),
  );
  const blocked = { route, discovery, challenge: false };
  if (!routeReleased(route, discovery) || !discovery.capabilities.bot_check)
    return blocked;
  if (route === "sign_in")
    return {
      ...blocked,
      challenge: discovery.capabilities.sign_in_methods.password,
    };
  if (route === "forgot_password") return { ...blocked, challenge: true };
  if (
    session !== "signed_out" ||
    !signUpOffered(discovery, route === "setup_link")
  )
    return blocked;
  if (route === "sign_up") return { ...blocked, challenge: true };

  const code = readSetupCode(query);
  if (!code) return blocked;
  // A signed-out setup read needs only the already checked release and its code.
  const setup = await readProxySetupLink(
    {
      headers: request.headers,
      device: request.cookies.get(deviceCookie)?.value,
    },
    code,
  ).then(projectSetupLink, (error: unknown) => {
    const ended = endedSetupLink(error);
    if (ended) return ended;
    throw error;
  });
  return { ...blocked, setup, challenge: setup.kind === "namespace" };
}

function fetchesAccountPage(headers: Headers): boolean {
  // Next normalizes its Flight headers in the proxy, but keeps Fetch Metadata
  // and the Accept header, including the one forwarded by fetch actions.
  return (
    headers.get("sec-fetch-dest") === "empty" ||
    headers.get("accept") === "text/x-component"
  );
}

/** Applies request context, the document policy and any refresh cookie changes. */
export function createProxy(
  host: Host,
): (request: NextRequest) => Promise<NextResponse> {
  checkHost(host);
  const configuredPrefix = new URL(host.bases.web).pathname.replace(
    /\/+$/u,
    "",
  );

  return async (request) => {
    const { path, prefix } = pathnameAtBase(request, configuredPrefix);
    const query = new URLSearchParams(
      Array.from(request.nextUrl.searchParams).filter(
        ([name]) => name !== "_rsc",
      ),
    );
    const namespace = namespaceCandidate(path, query);
    const search = query.toString();

    const documentPath = path.replace(/\/$/, "");
    const accountRoute =
      prefix === configuredPrefix
        ? accountDocumentRoute(matchRoute(documentPath)?.id)
        : undefined;
    const isDocument =
      !path.startsWith("/web/") &&
      documentPath !== "/web" &&
      documentPath !== "/auth/callback" &&
      !path.startsWith("/_next/") &&
      !staticPaths.has(documentPath) &&
      !request.headers.has("rsc") &&
      !request.headers.has("next-action") &&
      !(accountRoute && fetchesAccountPage(request.headers));

    const nonce = isDocument ? randomBytes(16).toString("base64") : undefined;
    const { session, changes } = await refreshChanges(host, request);
    const document =
      nonce && accountRoute
        ? session === "unreachable"
          ? "unavailable"
          : await authDocument(accountRoute, query, request, session).catch(
              (error: unknown) => {
                if (error instanceof WebApiError) return "unavailable" as const;
                throw error;
              },
            )
        : undefined;
    const provider =
      document !== "unavailable" && document?.challenge
        ? document.discovery.capabilities.bot_check?.provider
        : undefined;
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
      ...accountDocumentHeaders,
    ]) {
      headers.delete(name);
    }
    headers.set(addressHeader, `${prefix}${path}${search ? `?${search}` : ""}`);
    if (namespace !== null)
      headers.set(namespaceHeader, encodeURIComponent(namespace));
    if (document) writeAccountDocument(headers, document);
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
