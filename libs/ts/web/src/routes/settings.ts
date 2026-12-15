import { isRouteId, matchRoute, type PageRouteEntry, type PageRoutes } from ".";
import type { NavEntry } from "../slots";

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
    const target = URL.parse(href, base + "/");
    if (!target || target.origin !== origin.origin) return false;
    const candidate =
      target.pathname === prefix + path
        ? path
        : href.startsWith("/") && !href.startsWith("//") && !URL.parse(href)
          ? target.pathname
          : undefined;
    return (
      candidate === path && matchRoute(candidate, pages)?.id === current.id
    );
  });
}
