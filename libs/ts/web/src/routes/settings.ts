import { isRouteId, matchRoute, type PageRouteEntry, type PageRoutes } from ".";
import type { NavEntry } from "../slots";
import {
  navigationTarget,
  relativeWebPath,
  withinBasePath,
} from "./web-address";

export function settingsRouteScope(entry: PageRouteEntry | undefined) {
  if (entry?.path.match(/^\/settings(?:\/|$)/u)) return "person";
  if (entry?.path.match(/^\/\[namespace\]\/settings(?:\/|$)/u))
    return "namespace";
}

export function currentSettingsItem(
  base: string,
  path: string,
  entries: readonly NavEntry[],
  pages: PageRoutes,
) {
  const current = matchRoute(path, pages);
  if (!current || isRouteId(current.id)) return;
  const origin = new URL(base);
  const prefix = origin.pathname.replace(/\/+$/u, "");
  return entries.find(({ href }) => {
    if (/^[?#]/u.test(href)) return false;
    const target = navigationTarget(
      base,
      href,
      base.replace(/\/+$/u, "") + path,
    );
    if (
      !target ||
      target.origin !== origin.origin ||
      !withinBasePath(target.pathname, prefix)
    )
      return false;
    const candidate = matchRoute(relativeWebPath(base, target.pathname), pages);
    return (
      candidate?.id === current.id &&
      Object.keys(candidate.params).length ===
        Object.keys(current.params).length &&
      Object.entries(current.params).every(
        ([key, value]) => candidate.params[key] === value,
      )
    );
  });
}
