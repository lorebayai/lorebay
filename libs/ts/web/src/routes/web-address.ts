export function withinBasePath(path: string, prefix: string) {
  return path === prefix || path.startsWith(prefix + "/");
}

export function relativeWebPath(base: string, path: string) {
  const prefix = new URL(base).pathname.replace(/\/+$/u, "");
  return withinBasePath(path, prefix) ? path.slice(prefix.length) || "/" : path;
}

export function decodeSegment(segment: string) {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

/** A route's segments, decoded; nothing when one holds an encoded slash. */
export function decodePath(
  segments: readonly string[],
): readonly string[] | undefined {
  const path = segments.map(decodeSegment);
  return path.some((segment) => segment.includes("/")) ? undefined : path;
}

/** Whether two pathnames name one page, however each segment is percent-encoded. */
export function samePath(left: string, right: string): boolean {
  const segments = (path: string) =>
    path.split("/").filter(Boolean).map(decodeSegment);
  const others = segments(right);
  const own = segments(left);
  return (
    own.length === others.length &&
    own.every((segment, index) => segment === others[index])
  );
}

export function navigationTarget(base: string, href: string, current: string) {
  const configured = new URL(base);
  const prefix = configured.pathname.replace(/\/+$/u, "");
  const [path = ""] = href.split(/[?#]/u, 1);
  const packagePath = path.startsWith("/") && !path.startsWith("//");
  const origin = withinBasePath(path, prefix)
    ? configured.origin
    : base.replace(/\/+$/u, "");
  const target = URL.parse(packagePath ? origin + href : href, current);
  return target && (target.protocol === "http:" || target.protocol === "https:")
    ? target
    : undefined;
}

export function withPageQuery(
  base: string,
  destination: string,
  incoming: URLSearchParams,
  consumed: readonly string[] = [],
): string {
  const configured = new URL(base);
  const target = navigationTarget(base, destination, base);
  const prefix = configured.pathname.replace(/\/+$/u, "");
  if (
    !target ||
    target.origin !== configured.origin ||
    !withinBasePath(target.pathname, prefix)
  )
    return destination;

  const owned = new Set(target.searchParams.keys());
  const dropped = new Set(["next", "fresh", "lost", ...consumed]);
  for (const [name, value] of incoming) {
    if (!owned.has(name) && !dropped.has(name))
      target.searchParams.append(name, value);
  }
  return target.href;
}
