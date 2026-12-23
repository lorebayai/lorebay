const key = Symbol.for("@lorebay/web/navigation-start");

/** A client navigation, or the document's load; its page's reads began at or after `at` on `performance.now()`. */
export type Navigation = Readonly<{ at: number; kept?: true }>;

const documentLoad: Navigation = { at: 0 };

// Next can bundle the instrumentation client apart from the pages, so they share this through the global.
const store = globalThis as unknown as Record<symbol, Navigation | undefined>;

export function onRouterTransitionStart(
  _url: string,
  navigationType: "push" | "replace" | "traverse",
): void {
  // Back and Forward can draw a page kept from long ago, as old as the document at most.
  store[key] =
    navigationType === "traverse"
      ? { at: 0, kept: true }
      : { at: performance.now() };
}

export function latestNavigation(): Navigation {
  return store[key] ?? documentLoad;
}
