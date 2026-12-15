import { matchRoute, routes, type PageRoutes } from ".";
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
