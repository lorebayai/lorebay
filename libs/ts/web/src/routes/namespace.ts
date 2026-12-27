import { matchRoute, pageRoute, routes, type PageRoutes } from ".";
import { isReservedRoot } from "./reserved";

function firstPathSegment(path: string): string {
  const first = path.split("/")[1] ?? "";
  try {
    return decodeURIComponent(first);
  } catch {
    return first;
  }
}

export function namespaceCandidate(
  path: string,
  query: URLSearchParams,
  pages: PageRoutes = routes,
): string | null {
  const match = matchRoute(path, pages);
  if (match) return match.params.namespace ?? query.get("namespace");

  const first = firstPathSegment(path);
  return first && !isReservedRoot(first) ? first : query.get("namespace");
}

/** Whether a matched page names its namespace in `?namespace=`, its path having none. */
export function takesNamespaceQuery(
  match: { id: string; params: Readonly<Record<string, string>> } | null,
  pages: PageRoutes = routes,
): boolean {
  if (!match || match.params.namespace !== undefined) return false;
  const route = pageRoute(match.id, pages);
  return route?.frame === "shell" && route.surface !== "short_links";
}
