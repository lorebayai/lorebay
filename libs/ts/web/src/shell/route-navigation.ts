import type { MouseEvent } from "react";
import { hasAppearanceSettings } from "../capabilities";
import {
  matchRoute,
  pageRoute,
  routePath,
  routes,
  type RouteId,
  type PageRoutes,
} from "../routes";
import { takesNamespaceQuery } from "../routes/namespace";

type Params = Readonly<Record<string, string>>;
type NavigationSpace = {
  id: string;
  href: string;
  name?: string;
  lead?: boolean;
};

export type RouteNavigation = {
  released: ReadonlySet<string>;
  multipleLanguages?: boolean;
  restrictedTo?: readonly string[] | null;
  pageRoutes?: PageRoutes;
  namespace?: string;
  namespaceId?: string;
  permissions?: ReadonlySet<string>;
  /** Spaces the reader can open. Discoverable spaces alone grant no access. */
  spaces?: readonly NavigationSpace[];
  onNavigate?: (href: string) => void;
};

export type SceneScope = {
  namespace: string;
  spaceId: string;
  spaceSlug: string;
};

export type SceneNavigation = SceneScope & {
  navigation: RouteNavigation;
  webBase?: string;
};

type SceneRoute =
  | "space"
  | "goals"
  | "goal"
  | "goal_history"
  | "goal_live"
  | "tasks"
  | "task"
  | "task_live"
  | "request";

export function sceneRouteHref(
  base: string,
  { navigation, namespace, spaceId, spaceSlug }: SceneNavigation,
  route: SceneRoute,
  key?: string,
) {
  if (
    !namespace ||
    !spaceSlug ||
    !spaceId ||
    navigation.namespace !== namespace
  )
    return;
  if (
    (route === "goal" ||
      route === "goal_history" ||
      route === "goal_live" ||
      route === "task" ||
      route === "task_live" ||
      route === "request") &&
    !key
  )
    return;
  const params: Params = key
    ? { namespace, space: spaceSlug, key }
    : { namespace, space: spaceSlug };
  return allowedRouteHref(base, navigation, routePath(route, params), route, {
    spaceId,
    params,
  });
}

export function sceneScopeKey(
  { namespace, spaceId }: SceneScope,
  record?: string,
) {
  return viewStateKey(namespace, spaceId, record);
}

export function viewStateKey(
  ...values: readonly (string | number | boolean | null | undefined)[]
) {
  return values
    .map((value) => `${typeof value}:${encodeURIComponent(String(value))}`)
    .join("/");
}

const relativeOrigin = "https://lorebay.example.com";

function isWithin(path: string, base: string) {
  return path === base || path.startsWith(base + "/");
}

function configuredBase(base: string) {
  const parsed = URL.parse(base || "/", relativeOrigin);
  if (
    !parsed ||
    !["http:", "https:"].includes(parsed.protocol) ||
    parsed.username ||
    parsed.password ||
    base.startsWith("//")
  )
    return;
  return {
    origin: parsed.origin,
    prefix: parsed.pathname.replace(/\/+$/u, ""),
    absolute: URL.parse(base) !== null,
  };
}

export function relayedDecisionsHref(
  base: string,
  navigation: RouteNavigation,
  agentId?: string,
) {
  const path = basedRouteHref(base, "inbox");
  if (!path) return;
  const query = new URLSearchParams();
  if (navigation.namespace) query.set("namespace", navigation.namespace);
  query.set("view", "relayed");
  if (agentId) query.set("agent", agentId);
  return allowedRouteHref(
    base,
    navigation,
    `${path}?${query.toString()}`,
    "inbox",
    { selectNamespace: true },
  );
}

export function basedRouteHref(base: string, route: RouteId, params?: Params) {
  const configured = configuredBase(base);
  if (!configured) return;
  const { origin, prefix, absolute } = configured;
  return (absolute ? origin : "") + prefix + routePath(route, params);
}

function parseBaseTarget(base: string, href: string, asPackagePath = false) {
  if (href !== href.trim() || href.startsWith("//") || href.includes("\\"))
    return;
  const configured = configuredBase(base);
  if (!configured) return;
  const { origin, prefix, absolute } = configured;
  const inputIsAbsolute = URL.parse(href) !== null;
  const target = URL.parse(href, origin);
  if (
    !href ||
    !target ||
    target.origin !== origin ||
    !["http:", "https:"].includes(target.protocol) ||
    target.username ||
    target.password ||
    (inputIsAbsolute && (!absolute || !isWithin(target.pathname, prefix)))
  )
    return;
  const hasPrefix = isWithin(target.pathname, prefix);
  if (asPackagePath && (inputIsAbsolute || !prefix || !hasPrefix)) return;
  const alreadyBased = hasPrefix && !asPackagePath;
  const path = alreadyBased
    ? target.pathname.slice(prefix.length) || "/"
    : target.pathname;
  const suffix = target.href.slice(origin.length + target.pathname.length);
  return {
    target,
    path,
    resolvedHref:
      (absolute ? origin : "") +
      prefix +
      (alreadyBased && target.pathname === prefix ? "" : path) +
      suffix,
  };
}

function basedAddress(
  base: string,
  href: string,
  asPackagePath = false,
  pages: PageRoutes = routes,
) {
  const parsed = parseBaseTarget(base, href, asPackagePath);
  if (!parsed) return;
  const match = matchRoute(parsed.path, pages);
  if (!match) return;
  return {
    ...match,
    query: parsed.target.searchParams,
    href: parsed.resolvedHref,
  };
}

// Set only by a Storybook, whose stories draw pages ahead of their routes.
let drawUnbuilt = false;

/** Lets stories link to and draw the pages whose routes aren't `built` yet. */
export function drawUnbuiltPages() {
  drawUnbuilt = true;
}

export function routeIsVisible(
  navigation: Pick<
    RouteNavigation,
    "released" | "restrictedTo" | "pageRoutes" | "multipleLanguages"
  >,
  route: string,
) {
  const entry = pageRoute(route, navigation.pageRoutes);
  return (
    entry !== undefined &&
    (entry.built !== false || drawUnbuilt) &&
    (route === "settings_appearance"
      ? hasAppearanceSettings(navigation.released, navigation.multipleLanguages)
      : entry.surface === undefined ||
        navigation.released.has(entry.surface)) &&
    (navigation.restrictedTo == null || navigation.restrictedTo.includes(route))
  );
}

// The order the frame lists a space's sections in.
const spaceSections = [
  "goals",
  "tasks",
  "knowledge",
  "files",
  "space_feed",
  "space_members",
  "space_settings",
] as const;

/** The section a space's own address opens: the first one the frame shows. */
export function firstSpaceSection(
  navigation: Pick<RouteNavigation, "released" | "restrictedTo">,
  lead: boolean,
) {
  return spaceSections.find(
    (route) =>
      routeIsVisible(navigation, route) && (route !== "space_settings" || lead),
  );
}

type Destination = NonNullable<ReturnType<typeof basedAddress>>;
type DestinationOptions = {
  spaceId?: string;
  params?: Params;
  selectNamespace?: boolean;
};

function isAllowedDestination(
  base: string,
  navigation: RouteNavigation,
  target: Destination | undefined,
  expected: string | readonly string[] | undefined,
  { spaceId, params }: DestinationOptions,
): target is Destination {
  if (
    !target ||
    (expected !== undefined &&
      !(typeof expected === "string"
        ? target.id === expected
        : expected.includes(target.id))) ||
    !routeIsVisible(navigation, target.id) ||
    (params &&
      Object.entries(params).some(
        ([key, value]) => target.params[key] !== value,
      ))
  )
    return false;

  const entry = pageRoute(target.id, navigation.pageRoutes);
  if (!entry) return false;
  const { audience } = entry;
  if (
    audience === "signed_out" ||
    (typeof audience === "object" &&
      !navigation.permissions?.has(audience.permission)) ||
    (audience === "space_lead" && !navigation.permissions?.has("read_content"))
  )
    return false;

  const matchesNamespace = (value: string) =>
    value === navigation.namespace ||
    (navigation.namespaceId !== undefined && value === navigation.namespaceId);
  const namespace = target.params.namespace;
  const selections = target.query.getAll("namespace");
  if (
    (namespace !== undefined && !matchesNamespace(namespace)) ||
    (!namespace &&
      (selections.length > 1 ||
        (navigation.namespace !== undefined &&
          selections.length === 1 &&
          !matchesNamespace(selections[0] ?? ""))))
  )
    return false;

  if (target.params.space !== undefined || spaceId !== undefined) {
    if (!navigation.permissions?.has("read_content")) return false;
    return (
      navigation.spaces?.some((space) => {
        if (
          (spaceId !== undefined && space.id !== spaceId) ||
          (audience === "space_lead" && !space.lead)
        )
          return false;
        const matchesSpace = (location: Destination | undefined) =>
          location?.id === "space" &&
          location.params.namespace === navigation.namespace &&
          (target.params.space === undefined ||
            location.params.space === target.params.space);
        return (
          matchesSpace(
            basedAddress(base, space.href, false, navigation.pageRoutes),
          ) ||
          matchesSpace(
            basedAddress(base, space.href, true, navigation.pageRoutes),
          )
        );
      }) ?? false
    );
  }
  return true;
}

function withNamespace(address: Destination, namespace: string) {
  if (address.query.has("namespace")) return address.href;
  const { href } = address;
  const pathAndQuery = href.replace(/#.*$/u, "");
  const separator = !pathAndQuery.includes("?")
    ? "?"
    : /[?&]$/u.test(pathAndQuery)
      ? ""
      : "&";
  return (
    pathAndQuery +
    separator +
    new URLSearchParams({ namespace }).toString() +
    href.slice(pathAndQuery.length)
  );
}

/** `href` naming `namespace`, where it opens a page that takes one in its query. */
export function namespacedHref(
  base: string,
  href: string,
  namespace: string | undefined,
  pages?: PageRoutes,
) {
  // A fragment or a query alone stays on the page that shows the link.
  if (!namespace || /^[#?]/u.test(href)) return href;
  const target = basedAddress(base, href, false, pages);
  // `/` takes none itself, but leads to the start page with its query.
  return target && (target.id === "start" || takesNamespaceQuery(target, pages))
    ? withNamespace(target, namespace)
    : href;
}

/** Validates the address against the active frame and its caller-projected access. */
export function allowedRouteHref(
  base: string,
  navigation: RouteNavigation,
  href: string | undefined,
  expected?: string | readonly string[],
  options: DestinationOptions = {},
): string | undefined {
  if (!href) return;
  let target = basedAddress(base, href, false, navigation.pageRoutes);
  if (!isAllowedDestination(base, navigation, target, expected, options)) {
    if (expected === undefined) return;
    target = basedAddress(base, href, true, navigation.pageRoutes);
    if (!isAllowedDestination(base, navigation, target, expected, options))
      return;
  }
  return navigation.namespace &&
    (options.selectNamespace ||
      takesNamespaceQuery(target, navigation.pageRoutes))
    ? withNamespace(target, navigation.namespace)
    : target.href;
}

/** My agents, with the steps that connect a tool to the space open. */
export function connectToolAddress(
  agents: string,
  namespace: string,
  spaceId: string,
  tool?: string,
) {
  const url = new URL(agents, window.location.origin);
  url.searchParams.set("namespace", namespace);
  // Not `space`, which filters the Agents list.
  url.searchParams.set("connect", spaceId);
  if (tool) url.searchParams.set("tool", tool);
  return url.href;
}

export function externalWebHref(base: string, href: string) {
  const target = URL.parse(href);
  const configured = configuredBase(base);
  if (
    configured &&
    target &&
    ["http:", "https:"].includes(target.protocol) &&
    !target.username &&
    !target.password &&
    (target.origin !== configured.origin ||
      !isWithin(target.pathname, configured.prefix))
  )
    return target.href;
}

/** Projects a source once, without reclassifying a denied app route as external. */
export function allowedSourceHref(
  base: string,
  navigation: RouteNavigation,
  href: string | undefined,
  expected: string | readonly string[] | undefined,
  options: DestinationOptions,
) {
  const internal = allowedRouteHref(base, navigation, href, expected, options);
  if (internal || !href) return internal;
  const target = URL.parse(href);
  const configured = configuredBase(base);
  if (!target || !configured || href !== href.trim() || href.includes("\\"))
    return;
  if (target.origin === configured.origin) return;
  if (!configured.absolute) {
    if (
      typeof window !== "undefined" &&
      target.origin === window.location.origin
    )
      return;
    const matchesMount =
      configured.prefix && isWithin(target.pathname, configured.prefix);
    const path = matchesMount
      ? target.pathname.slice(configured.prefix.length) || "/"
      : target.pathname;
    if (
      matchesMount ||
      matchRoute(path, navigation.pageRoutes ?? routes)?.params.namespace ===
        navigation.namespace
    )
      return;
  }
  return externalWebHref(base, href);
}

/** Keeps only same-origin download URLs under the configured mount prefix. */
export function allowedDownloadHref(base: string, href: string | undefined) {
  if (
    !href ||
    href !== href.trim() ||
    href.startsWith("//") ||
    href.includes("\\")
  )
    return;
  const configured = configuredBase(base);
  if (!configured) return;
  const inputIsAbsolute = URL.parse(href) !== null;
  const target = URL.parse(href, configured.origin);
  if (
    !target ||
    target.origin !== configured.origin ||
    !["http:", "https:"].includes(target.protocol) ||
    target.username ||
    target.password ||
    (inputIsAbsolute && !configured.absolute)
  )
    return;
  if (
    !["/web/downloads", "/web/exports"].some((route) => {
      const prefix = configured.prefix + route;
      return (
        isWithin(target.pathname, prefix) &&
        target.pathname.length > prefix.length + 1
      );
    })
  )
    return;
  const suffix = target.href.slice(
    configured.origin.length + target.pathname.length,
  );
  return (
    (configured.absolute ? configured.origin : "") + target.pathname + suffix
  );
}

/** Allows only the app's authenticated file-content download handler within the active space scope. */
export function allowedFileContentHref(
  base: string,
  navigation: RouteNavigation,
  href: string | undefined,
  { namespace, spaceId, spaceSlug }: SceneScope,
): string | undefined {
  if (!href) return;
  const parsed = parseBaseTarget(base, href, false);
  if (
    !parsed ||
    parsed.path !== "/web/file-content" ||
    parsed.target.hash !== "" ||
    !navigation.permissions?.has("read_content") ||
    !namespace ||
    navigation.namespace !== namespace ||
    !navigation.spaces?.some((space) => space.id === spaceId)
  )
    return;
  const query = parsed.target.searchParams;
  const queryNamespace = query.get("namespace");
  const querySpace = query.get("space");
  const namespaceMatches =
    queryNamespace === namespace ||
    (navigation.namespaceId !== undefined &&
      queryNamespace === navigation.namespaceId);
  const spaceMatches = querySpace === spaceSlug || querySpace === spaceId;
  if (!namespaceMatches || !spaceMatches || !query.get("file")) return;
  return parsed.resolvedHref;
}

export function isPlainLinkClick(event: MouseEvent) {
  return (
    !event.defaultPrevented &&
    event.button === 0 &&
    !event.altKey &&
    !event.ctrlKey &&
    !event.metaKey &&
    !event.shiftKey
  );
}

export function followRouteLink(
  event: MouseEvent,
  href: string,
  onNavigate?: (href: string) => void,
) {
  if (!onNavigate || !isPlainLinkClick(event)) return;
  event.preventDefault();
  onNavigate(href);
}
