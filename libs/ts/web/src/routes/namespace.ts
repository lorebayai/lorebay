import { matchRoute } from ".";
import { isReservedRoot } from "./reserved";

export function firstPathSegment(path: string): string {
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
): string | null {
  const match = matchRoute(path);
  if (match) return match.params.namespace ?? query.get("namespace");

  const first = firstPathSegment(path);
  return first && !isReservedRoot(first) ? first : query.get("namespace");
}
