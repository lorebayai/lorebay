/** Resolves `path`, which has no leading slash, under `base`, keeping the base's own path. */
export function at(base: string, path: string): URL {
  return new URL(path, base.endsWith("/") ? base : `${base}/`);
}
