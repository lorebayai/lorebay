import "server-only";

import { randomBytes } from "node:crypto";
import { NextResponse, type NextRequest } from "next/server";
import { z } from "zod";

import { getAppearance } from "../api/accounts";
import { getNamespace, listNamespaces } from "../api/namespaces";
import { isReleased, releasedSurfaces, signUpOffered } from "../capabilities";
import { checkHost, type Bases, type Host, type HostContext } from "../host";
import {
  actionSessionHeader,
  pageDraftHeader,
  pageReaderHeader,
} from "../live/session-headers";
import { createPageRoutes, matchRoute, isRouteId, routePath } from "../routes";
import { namespaceCandidate, takesNamespaceQuery } from "../routes/namespace";
import {
  relativeWebPath,
  samePath,
  withPageQuery,
} from "../routes/web-address";
import {
  accountDocumentHeaders,
  accountDocumentRoute,
  projectAccountDiscovery,
  projectSetupLink,
  readSetupCode,
  refusedSetupLink,
  routeReleased,
  writeAccountDocument,
  type AccountDocumentRoute,
} from "./account-document";
import {
  accountDeletedHeader,
  addressHeader,
  inboxDocumentHeader,
  languageHeader,
  namespaceHeader,
  signInEndedHeader,
  webAddress,
  type InboxDocumentRestriction,
} from "./address";
import { appearanceHeader, type AppearanceSnapshot } from "./appearance";
import {
  readProxyDiscovery,
  readProxySetupLink,
  readProxyWithSession,
  WebApiError,
} from "./caller";
import { getConfig } from "./config";
import { inboxNavigation, isInboxScopeDenial } from "./gate";
import {
  acceptedLanguages,
  languageCookie,
  matchedLocale,
  matchSingleLocale,
  offeredLocales,
} from "./locale";
import { collectNamespaces, resolveNamespace } from "./namespace";
import { requestLocale } from "./request-locale";
import {
  acceptsSignIn,
  endedSignInAddress,
  sessionRefusalAddress,
  signInAddress,
} from "./session";
import {
  deviceCookie,
  sessionCookie,
  tenantCookie,
  type CookieChanges,
  type SessionCookies,
  type SessionRefresh,
  type SessionState,
  type WebSession,
} from "./session-cookie";

const cspHeader = "Content-Security-Policy";
const nonceHeader = "x-nonce";
const namespaceId = z.uuid();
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
    .sort(([left], [right]) => (left < right ? -1 : left > right ? 1 : 0));
  return [session.userId, session.accessToken, ...sharedCookies.flat()]
    .map((part) => `${String(part.length)}:${part}`)
    .join("");
}

function refresh(
  key: string,
  adapter: WebSession,
  cookies: SessionCookies,
  headers: Headers,
): Promise<SessionRefresh> {
  let inFlight = refreshes.get(adapter);
  if (!inFlight) {
    inFlight = new Map();
    refreshes.set(adapter, inFlight);
  }
  const pending = inFlight.get(key);
  if (pending) return pending;

  const running = Promise.resolve()
    .then(() => adapter.refresh(cookies, headers))
    .finally(() => inFlight.delete(key));
  inFlight.set(key, running);
  return running;
}

async function refreshChanges(
  host: Host,
  request: NextRequest,
): Promise<{
  session: SessionState["kind"];
  verified?: Extract<SessionState, { kind: "signed_in" }> | null;
  changes?: CookieChanges;
  ended?: true;
  accountDeleted?: true;
}> {
  const cookies = Object.fromEntries(
    request.cookies.getAll().map(({ name, value }) => [name, value]),
  );
  const session = await host.session.read(cookies);
  if (session.kind !== "signed_in") return { session: session.kind };
  if (session.expiresAt.getTime() - Date.now() >= 90_000)
    return { session: session.kind, verified: session };

  const key = sessionIdentity(session, cookies);
  const result = await refresh(key, host.session, cookies, request.headers);
  if (result.kind === "refreshed")
    return {
      session: result.state.kind,
      changes: result.changes,
      verified: result.state,
    };
  if (result.kind === "refused")
    return {
      session: "signed_out",
      ended: true,
      ...(result.reason === "account_deleted"
        ? { accountDeleted: true as const }
        : {}),
      verified: null,
      changes: host.session.clear(cookies),
    };
  return {
    session: "unreachable",
    verified: session.expiresAt.getTime() > Date.now() ? session : null,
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

function isMalformed(path: string): boolean {
  try {
    decodeURIComponent(path);
    return false;
  } catch {
    return true;
  }
}

async function authDocument(
  route: AccountDocumentRoute,
  query: URLSearchParams,
  request: NextRequest,
  token: string | undefined,
  discover: () => ReturnType<typeof readProxyDiscovery>,
) {
  const discovery = projectAccountDiscovery(await discover());
  const blocked = { route, discovery, challenge: false };
  if (!routeReleased(route, discovery) || !discovery.capabilities.bot_check)
    return blocked;
  if (route === "sign_in")
    return {
      ...blocked,
      challenge: discovery.capabilities.sign_in_methods.password,
    };
  if (route === "forgot_password") return { ...blocked, challenge: true };
  if (!signUpOffered(discovery, route === "setup_link")) return blocked;
  // A browser the server accepts leaves the sign-up page before it is drawn.
  if (route === "sign_up") return { ...blocked, challenge: true };

  const code = readSetupCode(query);
  if (!code) return blocked;
  const proxy = {
    headers: request.headers,
    device: request.cookies.get(deviceCookie)?.value,
  };
  if (
    token !== undefined &&
    (await acceptsSignIn(() =>
      readProxyWithSession(listNamespaces, { limit: 1 }, proxy, token),
    ))
  )
    return blocked;
  // A signed-out setup read needs only the already checked release and its code.
  const setup = await readProxySetupLink(proxy, code).then(
    projectSetupLink,
    (error: unknown) => {
      const refused = refusedSetupLink(error);
      if (refused) return refused;
      throw error;
    },
  );
  return { ...blocked, setup, challenge: setup.kind === "namespace" };
}

function fetchesPage(headers: Headers): boolean {
  // Next normalizes its Flight headers in the proxy, but keeps Fetch Metadata
  // and the Accept header, including the one forwarded by fetch actions.
  return (
    headers.get("sec-fetch-dest") === "empty" ||
    headers.get("accept") === "text/x-component"
  );
}

type PagePreflight =
  { kind: InboxDocumentRestriction } | { kind: "redirect"; address: URL };

async function preflightPage(
  host: Host,
  request: NextRequest,
  address: string,
  {
    requested,
    inbox,
    completeNamespace,
    forAnyone,
  }: {
    requested: string | null;
    inbox: boolean;
    completeNamespace: boolean;
    forAnyone: boolean;
  },
  token: string,
  discover: () => ReturnType<typeof readProxyDiscovery>,
): Promise<PagePreflight | undefined> {
  const { bases } = host;
  let context: HostContext;
  try {
    const discovery = inbox ? await discover() : undefined;
    const surfaces = discovery && releasedSurfaces(discovery);
    if (!completeNamespace && (!surfaces || !isReleased("inbox", surfaces)))
      return;
    const proxy = {
      headers: request.headers,
      device: request.cookies.get(deviceCookie)?.value,
    };
    const result = await resolveNamespace(
      {
        address,
        bases,
        currentId: request.cookies.get(tenantCookie)?.value,
        requested,
      },
      {
        list: () =>
          collectNamespaces((input) =>
            readProxyWithSession(listNamespaces, input, proxy, token),
          ),
        read: (namespace) =>
          readProxyWithSession(getNamespace, { namespace }, proxy, token),
        surfaces: async () => surfaces ?? releasedSurfaces(await discover()),
      },
    );
    if (completeNamespace) {
      const target = new URL(address, bases.web);
      if (result.kind === "move")
        return {
          kind: "redirect",
          address: new URL(
            withPageQuery(bases.web, result.address, target.searchParams),
          ),
        };
      if (result.kind === "unknown") return { kind: "scope-denied" };
      if (requested === null) {
        target.searchParams.set("namespace", result.namespace.slug);
        return { kind: "redirect", address: target };
      }
    }
    if (!discovery || !surfaces || !isReleased("inbox", surfaces)) return;
    if (result.kind === "unknown" && result.coreDenied)
      return { kind: "scope-denied" };
    if (result.kind !== "current") return;
    context = {
      namespace: result.namespace,
      surfaces,
      capabilities: discovery.capabilities,
      space: null,
      locale: (await requestLocale(request.headers)) ?? "en",
    };
  } catch (error) {
    if (!(error instanceof WebApiError)) throw error;
    const refusal =
      sessionRefusalAddress(bases, error, address) ??
      (error.kind === "problem" && error.status === 401
        ? signInAddress(bases, address)
        : undefined);
    // A page for everyone shows a refused reader as signed out, which its own gate does.
    if (refusal)
      return forAnyone ? undefined : { kind: "redirect", address: refusal };
    if (isInboxScopeDenial(error)) return { kind: "scope-denied" };
    if (
      completeNamespace ||
      error.kind !== "problem" ||
      error.status >= 500 ||
      error.status === 429
    )
      return { kind: "unavailable" };
    return;
  }
  if (inboxNavigation(host.restrictedTo?.(context)).kind === "denied")
    return { kind: "denied" };
}

// Next answers 500 when its route matcher can't decode a parameter, so no route may see one.
function notFoundPage(request: NextRequest, headers: Headers): NextResponse {
  const target = request.nextUrl.clone();
  target.pathname = "/_not-found";
  return NextResponse.rewrite(target, { status: 404, request: { headers } });
}

function emptyNotFound(): NextResponse {
  return new NextResponse(null, {
    status: 404,
    headers: { "Cache-Control": "private, no-store" },
  });
}

async function readLocaleAppearance(
  request: NextRequest,
  {
    accessToken,
    userId: viewerId,
  }: Extract<SessionState, { kind: "signed_in" }>,
): Promise<AppearanceSnapshot | undefined> {
  try {
    const appearance = await readProxyWithSession(
      getAppearance,
      {},
      {
        headers: request.headers,
        device: request.cookies.get(deviceCookie)?.value,
      },
      accessToken,
    );
    return { viewerId, appearance };
  } catch (error) {
    if (!(error instanceof WebApiError)) return undefined;
    const { status, code, kind } = error;
    return { viewerId, refusal: { status, code, kind } };
  }
}

/** Applies request context, the document policy and any refresh cookie changes. */
export function createProxy(
  host: Host,
): (request: NextRequest) => Promise<NextResponse> {
  checkHost(host);
  const pages = createPageRoutes(host.routes, {});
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
    const namespace = namespaceCandidate(path, query, pages);
    const documentPath = path.replace(/\/$/, "");
    const widgetRead =
      documentPath === "/web/home-data" ||
      documentPath === "/web/overview-data";
    const matchedRoute = matchRoute(documentPath, pages);
    const completeNamespace = takesNamespaceQuery(matchedRoute, pages)
      ? namespace === null || namespaceId.safeParse(namespace).success
      : matchedRoute !== null &&
        pages[matchedRoute.id]?.frame === "shell" &&
        namespaceId.safeParse(matchedRoute.params.namespace).success;
    const search = query.toString();
    // A reverse proxy can strip the public base before forwarding the page.
    const addressPrefix = completeNamespace ? configuredPrefix : prefix;
    const address = `${addressPrefix}${path}${search ? `?${search}` : ""}`;
    const mountedRoute =
      prefix === configuredPrefix ? matchedRoute?.id : undefined;
    // Set before any API read and over a caller's own value, so pages and reads agree.
    const offered = offeredLocales(host.locales, getConfig().localeFixture);
    const langHint =
      mountedRoute === "unsubscribe"
        ? request.nextUrl.searchParams.getAll("lang")[0]
        : undefined;
    const hintedLocale = langHint
      ? matchSingleLocale(langHint, offered)
      : undefined;
    const browserLocale = matchedLocale(
      acceptedLanguages(request.headers.get("accept-language")),
      offered,
    );
    const picked = request.cookies.get(languageCookie)?.value;
    const cookieLocale = picked
      ? matchSingleLocale(picked, offered)
      : undefined;
    let language = hintedLocale ?? cookieLocale ?? browserLocale;
    request.headers.set(languageHeader, language ?? "en");
    let discovery: ReturnType<typeof readProxyDiscovery> | undefined;
    const discover = () => (discovery ??= readProxyDiscovery(request.headers));
    const localizes = offered.length > 1 && !path.startsWith("/_next/");
    const defaultLocale = async () => {
      const fallback = await discover().then(
        (answer) => answer.default_language,
        () => undefined,
      );
      return fallback && offered.includes(fallback) ? fallback : "en";
    };
    if (localizes && !language && !widgetRead) {
      language = await defaultLocale();
      request.headers.set(languageHeader, language);
    }
    const accountRoute = accountDocumentRoute(
      mountedRoute && isRouteId(mountedRoute) ? mountedRoute : undefined,
    );
    const isData =
      path.startsWith("/web/") ||
      documentPath === "/web" ||
      path.startsWith("/_next/");
    const signsOut =
      request.method === "POST" && documentPath === "/web/sign-out";
    const malformed = isMalformed(path);
    const isPageRequest =
      !isData &&
      !request.headers.has("next-action") &&
      (request.method === "GET" || request.method === "HEAD");
    const isDocument =
      !isData &&
      !(malformed && !isPageRequest) &&
      documentPath !== "/auth/callback" &&
      !staticPaths.has(documentPath) &&
      !request.headers.has("rsc") &&
      !request.headers.has("next-action") &&
      !(accountRoute && fetchesPage(request.headers));

    const nonce = isDocument ? randomBytes(16).toString("base64") : undefined;
    const { session, verified, changes, ended, accountDeleted } =
      await refreshChanges(host, request);
    const pageReader = request.headers.get(pageReaderHeader);
    if (request.headers.has("next-action") && pageReader !== null) {
      let refusal: "changed" | "ended" | undefined;
      if (verified && verified.userId !== pageReader) refusal = "changed";
      else if (
        request.headers.has(pageDraftHeader) &&
        session !== "unreachable"
      ) {
        // The action handles an unavailable account store; only a definite refusal ends the page.
        const accepted =
          verified &&
          (await acceptsSignIn(() =>
            readProxyWithSession(
              listNamespaces,
              { limit: 1 },
              {
                headers: request.headers,
                device: request.cookies.get(deviceCookie)?.value,
              },
              verified.accessToken,
            ),
          ).catch(() => true));
        if (!accepted) refusal = "ended";
      }
      if (refusal) {
        const response = new NextResponse(null, {
          status: 401,
          headers: {
            "Cache-Control": "private, no-store",
            [actionSessionHeader]: refusal,
          },
        });
        if (verified)
          for (const change of changes?.cookies ?? [])
            response.cookies.set(change);
        return response;
      }
    }
    for (const change of changes?.cookies ?? []) {
      if (change.maxAge === 0) request.cookies.delete(change.name);
      else request.cookies.set(change.name, change.value);
    }
    let appearance: AppearanceSnapshot | undefined;
    if (localizes && verified && mountedRoute !== "second_step") {
      appearance = await readLocaleAppearance(request, verified);
      if (appearance && "appearance" in appearance) {
        const choice = appearance.appearance.language;
        language =
          hintedLocale ??
          (choice && offered.includes(choice) ? choice : undefined) ??
          browserLocale;
        if (!language && !widgetRead) language = await defaultLocale();
        request.headers.set(languageHeader, language ?? "en");
      }
    }
    const inbox = mountedRoute === "inbox";
    // Next keeps the action's original URL when it follows a redirect for Flight data.
    const needsDocument =
      isPageRequest &&
      verified &&
      completeNamespace &&
      fetchesPage(request.headers);
    const preflight =
      !needsDocument && isPageRequest && (inbox || completeNamespace)
        ? verified
          ? await preflightPage(
              host,
              request,
              address,
              {
                requested: namespace,
                inbox,
                completeNamespace,
                forAnyone:
                  matchedRoute !== null &&
                  pages[matchedRoute.id]?.audience === "any",
              },
              verified.accessToken,
              discover,
            )
          : inbox && verified === null
            ? {
                kind: "redirect" as const,
                address: accountDeleted
                  ? webAddress(host.bases, routePath("account_deleted"))
                  : (ended ? endedSignInAddress : signInAddress)(
                      host.bases,
                      address,
                    ),
              }
            : session === "unreachable"
              ? { kind: "unavailable" as const }
              : undefined
        : undefined;
    const document =
      nonce && accountRoute
        ? session === "unreachable"
          ? "unavailable"
          : await authDocument(
              accountRoute,
              query,
              request,
              verified?.accessToken,
              discover,
            ).catch((error: unknown) => {
              if (error instanceof WebApiError) return "unavailable" as const;
              throw error;
            })
        : undefined;
    const provider =
      document !== "unavailable" && document?.challenge
        ? document.discovery.capabilities.bot_check?.provider
        : undefined;
    const policy = nonce
      ? documentPolicy(host.bases, nonce, getConfig().development, provider)
      : undefined;
    const headers = new Headers(request.headers);
    // Widget reads already ask for discovery, which supplies the default language.
    if (widgetRead && localizes && !language) headers.delete(languageHeader);
    for (const name of [
      nonceHeader,
      cspHeader,
      namespaceHeader,
      addressHeader,
      signInEndedHeader,
      accountDeletedHeader,
      inboxDocumentHeader,
      appearanceHeader,
      ...accountDocumentHeaders,
    ]) {
      headers.delete(name);
    }
    // Next intercepts on `Next-Url` alone: after a page's own address, or a short link it reads
    // as an org and a space, the target would open beside it.
    const from = headers.get("next-url");
    const previous =
      from && matchRoute(relativeWebPath(host.bases.web, from), pages);
    const shortLink = previous && pages[previous.id]?.surface === "short_links";
    if (from !== null && (shortLink || samePath(from, path)))
      headers.delete("next-url");
    if (appearance && (request.method === "GET" || request.method === "HEAD")) {
      headers.set(
        appearanceHeader,
        encodeURIComponent(JSON.stringify(appearance)),
      );
    }
    headers.set(addressHeader, address);
    if (ended) headers.set(signInEndedHeader, "1");
    if (accountDeleted) headers.set(accountDeletedHeader, "1");
    if (namespace !== null)
      headers.set(namespaceHeader, encodeURIComponent(namespace));
    if (document) writeAccountDocument(headers, document);
    if (preflight && preflight.kind !== "redirect")
      headers.set(inboxDocumentHeader, preflight.kind);
    if (nonce && policy) {
      headers.set(nonceHeader, nonce);
      headers.set(cspHeader, policy);
    }

    const response = needsDocument
      ? new NextResponse(null, { status: 204 })
      : preflight?.kind === "redirect"
        ? NextResponse.redirect(preflight.address)
        : malformed
          ? isPageRequest
            ? notFoundPage(request, headers)
            : emptyNotFound()
          : NextResponse.next({
              status:
                preflight?.kind === "denied" ||
                preflight?.kind === "scope-denied"
                  ? 404
                  : undefined,
              request: { headers },
            });
    if (changes) {
      for (const [name, value] of Object.entries(changes.headers)) {
        response.headers.set(name, value);
      }
      for (const change of changes.cookies) {
        // Leave ended session cookies on data reads so the follow-up reload still reports why.
        // Sign-out's handler can't see them, so they expire here.
        if (ended && isData && !signsOut) continue;
        response.cookies.set(change);
      }
    }
    if (needsDocument || preflight || changes)
      response.headers.set("Cache-Control", "private, no-store");
    response.headers.delete(inboxDocumentHeader);
    response.headers.delete(cspHeader);
    if (policy) response.headers.set(cspHeader, policy);
    return response;
  };
}
