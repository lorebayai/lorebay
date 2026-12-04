import type { MouseEvent } from "react";
import type { Surface } from "../api/discovery";
import { isReleased } from "../release";
import { matchRoute, routePath, routes, type RouteId } from "../routes";

type Params = Readonly<Record<string, string>>;
type NavigationSpace = { id: string; href: string; lead?: boolean };

export type RouteNavigation = {
  released?: ReadonlySet<Surface>;
  restrictedTo?: readonly RouteId[] | null;
  namespace?: string;
  permissions?: ReadonlySet<string>;
  /** Spaces the reader can open. Discoverable spaces alone grant no access. */
  spaces?: readonly NavigationSpace[];
  onNavigate?: (href: string) => void;
};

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

export function basedRouteHref(base: string, route: RouteId, params?: Params) {
  const configured = configuredBase(base);
  if (!configured) return;
  const { origin, prefix, absolute } = configured;
  return (absolute ? origin : "") + prefix + routePath(route, params);
}

function basedAddress(base: string, href: string) {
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
  const path = isWithin(target.pathname, prefix)
    ? target.pathname.slice(prefix.length) || "/"
    : target.pathname;
  const match = matchRoute(path);
  if (!match) return;
  const suffix = target.href.slice(origin.length + target.pathname.length);
  return {
    ...match,
    query: target.searchParams,
    href:
      (absolute ? origin : "") +
      prefix +
      (target.pathname === prefix ? "" : path) +
      suffix,
  };
}

export function routeIsVisible(
  navigation: Pick<RouteNavigation, "released" | "restrictedTo">,
  route: RouteId,
) {
  return (
    isReleased(routes[route].surface, navigation.released) &&
    (navigation.restrictedTo == null || navigation.restrictedTo.includes(route))
  );
}

/** Validates the address against the active frame and its caller-projected access. */
export function allowedRouteHref(
  base: string,
  navigation: RouteNavigation,
  href: string | undefined,
  expected?: RouteId | readonly RouteId[],
  { spaceId, params }: { spaceId?: string; params?: Params } = {},
): string | undefined {
  const target = href && basedAddress(base, href);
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
    return;

  const { audience } = routes[target.id];
  if (
    audience === "signed_out" ||
    (typeof audience === "object" &&
      !navigation.permissions?.has(audience.permission)) ||
    (audience === "space_lead" && !navigation.permissions?.has("read_content"))
  )
    return;

  const namespace = target.params.namespace;
  const selections = target.query.getAll("namespace");
  if (
    (namespace !== undefined && namespace !== navigation.namespace) ||
    (!namespace &&
      (selections.length > 1 ||
        (navigation.namespace !== undefined &&
          selections.length === 1 &&
          selections[0] !== navigation.namespace)))
  )
    return;

  if (target.params.space !== undefined || spaceId !== undefined) {
    if (!navigation.permissions?.has("read_content")) return;
    const accessible = navigation.spaces?.some((space) => {
      if (
        (spaceId !== undefined && space.id !== spaceId) ||
        (audience === "space_lead" && !space.lead)
      )
        return false;
      const location = basedAddress(base, space.href);
      return (
        location?.id === "space" &&
        location.params.namespace === navigation.namespace &&
        (target.params.space === undefined ||
          location.params.space === target.params.space)
      );
    });
    if (!accessible) return;
  }
  return target.href;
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
