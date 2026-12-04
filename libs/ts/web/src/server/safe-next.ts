import "server-only";

/** Returns a safe same-origin return path with its query and fragment, or the start path. */
export function safeNext(next: unknown, web: string): string {
  if (
    typeof next !== "string" ||
    !next.startsWith("/") ||
    next.startsWith("//")
  ) {
    return "/";
  }

  try {
    if (/[\\\p{Cc}]/u.test(decodeURIComponent(next))) return "/";

    const origin = new URL(web).origin;
    const target = new URL(next, origin);
    return target.origin === origin && !target.pathname.startsWith("//")
      ? next
      : "/";
  } catch {
    return "/";
  }
}
