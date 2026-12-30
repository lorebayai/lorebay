import { Blocks } from "lucide-react";
import type { NavMode } from "../host";
import {
  allowedRouteHref,
  type RouteNavigation,
} from "../shell/route-navigation";
import {
  isRouteId,
  matchRoute,
  pageRoute,
  routePath,
  routes,
  type PageRoutes,
} from ".";

export function modeRedirect(
  mode: ReturnType<NavMode> | undefined,
  id: string,
) {
  return mode && Object.hasOwn(mode.redirects, id)
    ? mode.redirects[id]
    : undefined;
}

export function visibleModeEntries(
  mode: ReturnType<NavMode> | undefined,
  pages: PageRoutes = routes,
) {
  return mode?.entries.filter(
    (id) => pageRoute(id, pages) && modeRedirect(mode, id) === undefined,
  );
}

type Params = Readonly<Record<string, string>>;
export type PageNavItem = {
  id: string;
  label: string;
  href: string;
  place: "rail" | "tabs" | "spaces";
  current: boolean;
};

function pageAddress(
  base: string,
  pages: PageRoutes,
  navigation: RouteNavigation,
  id: string,
  params: Params,
) {
  let path: string;
  try {
    path = routePath(id, params, pages);
  } catch {
    return;
  }
  const match = matchRoute(path, pages);
  if (match?.id !== id) return;
  return allowedRouteHref(
    base,
    { ...navigation, pageRoutes: pages },
    path,
    id,
    {
      params: match.params,
      selectNamespace:
        match.params.space !== undefined &&
        match.params.namespace === undefined,
    },
  );
}

export function pageNavigation(
  base: string,
  pages: PageRoutes,
  navigation: RouteNavigation,
  params: Params,
  currentId?: string,
): PageNavItem[] {
  return Object.entries(pages).flatMap(([id, entry]) => {
    if (!entry || isRouteId(id)) return [];
    if (
      navigation.restrictedTo == null &&
      /^\/(?:\[namespace\]\/)?settings(?:\/|$)/u.test(entry.path)
    )
      return [];
    const place = navigation.restrictedTo != null ? "rail" : entry.nav;
    if (place !== "rail" && place !== "tabs" && place !== "spaces") return [];
    const href = pageAddress(base, pages, navigation, id, params);
    return href
      ? [
          {
            id,
            label: entry.searchName ?? id,
            href,
            place,
            current: id === currentId,
          },
        ]
      : [];
  });
}

export function pageSearchTargets(
  base: string,
  pages: PageRoutes,
  navigation: RouteNavigation,
  params: Params,
) {
  return Object.entries(pages).flatMap(([id, entry]) => {
    if (!entry?.searchName) return [];
    const title = entry.searchName;
    if (entry.path.includes("/[space]")) {
      return (navigation.spaces ?? []).flatMap((space) => {
        const prefix = new URL(base).pathname.replace(/\/$/u, "");
        const path = new URL(space.href, base).pathname;
        const match = matchRoute(path.slice(prefix.length) || "/", pages);
        if (
          match?.id !== "space" ||
          (params.space && match.params.space !== params.space)
        )
          return [];
        const href = pageAddress(
          base,
          pages,
          { ...navigation, spaces: [space] },
          id,
          match.params,
        );
        return href
          ? [
              {
                id: `${id}:${href}`,
                title,
                href,
                icon: Blocks,
                description: undefined,
                trailing:
                  match.params.space === params.space
                    ? undefined
                    : (space.name ?? match.params.space),
              },
            ]
          : [];
      });
    }
    const href = pageAddress(base, pages, navigation, id, params);
    return href
      ? [
          {
            id: `${id}:${href}`,
            title,
            href,
            icon: Blocks,
            description: undefined,
          },
        ]
      : [];
  });
}
