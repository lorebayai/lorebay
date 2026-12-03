"use client";

import { useSyncExternalStore } from "react";

const reducedMotionQuery = "(prefers-reduced-motion: reduce)";

function subscribeToReducedMotionQuery(onChange: () => void) {
  const query = window.matchMedia(reducedMotionQuery);
  query.addEventListener("change", onChange);
  return () => {
    query.removeEventListener("change", onChange);
  };
}

function matchesReducedMotionQuery() {
  return window.matchMedia(reducedMotionQuery).matches;
}

function serverMatchesReducedMotionQuery() {
  return false;
}

export function usePrefersReducedMotion() {
  return useSyncExternalStore(
    subscribeToReducedMotionQuery,
    matchesReducedMotionQuery,
    serverMatchesReducedMotionQuery,
  );
}
