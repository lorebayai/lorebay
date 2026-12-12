/** Resolves `path`, which has no leading slash, under `base`, keeping the base's own path. */
export function at(base: string, path: string): URL {
  return new URL(path, base.endsWith("/") ? base : `${base}/`);
}

function sortedQuery(url: URL): string {
  const query = new URLSearchParams(url.search);
  query.sort();
  return query.toString();
}

/** Whether `actual` is `expected`: the same origin, path and query, in any order. */
export function sameAddress(actual: URL, expected: URL): boolean {
  return (
    actual.origin === expected.origin &&
    actual.pathname === expected.pathname &&
    sortedQuery(actual) === sortedQuery(expected)
  );
}

// A `next` value is a path on the web's origin, with or without the web base's own path.
function returnTarget(next: string, web: string): URL | undefined {
  if (!next.startsWith("/") || next.startsWith("//")) return;

  try {
    if (/[\\\p{Cc}]/u.test(decodeURIComponent(next))) return;
    const base = new URL(web);
    const target = new URL(next, base.origin);
    if (target.origin !== base.origin || target.pathname.startsWith("//"))
      return;

    const prefix = base.pathname.replace(/\/+$/u, "");
    if (
      target.pathname !== prefix &&
      !target.pathname.startsWith(prefix + "/")
    ) {
      target.pathname = prefix + target.pathname;
    }
    return target;
  } catch {
    return undefined;
  }
}

/** Whether `url` is the sign-in page under `web`, returning to `destination`, or to no page when it is absent. */
export function isSignInFor(url: URL, web: string, destination?: URL): boolean {
  const signIn = at(web, "sign-in");
  if (url.origin !== signIn.origin || url.pathname !== signIn.pathname) {
    return false;
  }
  const nextValues = url.searchParams.getAll("next");
  if (destination === undefined) return nextValues.length === 0;
  const [next] = nextValues;
  if (nextValues.length !== 1 || next === undefined) return false;
  const target = returnTarget(next, web);
  return target !== undefined && sameAddress(target, destination);
}
