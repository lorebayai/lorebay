"use client";

import { useEffect, useEffectEvent } from "react";

const mark = "__lorebayBackStep";
let steppedAt: string | undefined;
let leaving: Promise<void> | undefined;

function onStep() {
  const state = window.history.state as Record<string, unknown> | null;
  return Boolean(state?.[mark]);
}

function step(write: "pushState" | "replaceState") {
  window.history[write](
    { ...window.history.state, [mark]: true },
    "",
    window.location.href,
  );
  steppedAt = window.location.href;
}

/** Leaves the step's history entry. Await it before a refresh or navigation, which going back would cancel. */
export function leaveBackStep(): Promise<void> {
  steppedAt = undefined;
  if (!leaving && onStep())
    leaving = new Promise((resolve) => {
      window.addEventListener(
        "popstate",
        () => {
          leaving = undefined;
          resolve();
        },
        { once: true },
      );
      window.history.back();
    });
  return leaving ?? Promise.resolve();
}

/** While `open`, adds a history entry so Back calls `back`, which returns whether it stays open. */
export function useBackStep(
  open: boolean,
  enabled: boolean,
  back: () => boolean,
) {
  const stays = useEffectEvent(back);
  // Runs on every render: a router refresh rewrites the entry's state without the mark.
  useEffect(() => {
    if (leaving) return;
    if (!open) {
      void leaveBackStep();
      return;
    }
    if (!enabled) return;
    if (!onStep())
      step(steppedAt === window.location.href ? "replaceState" : "pushState");
    const pop = () => {
      if (leaving || onStep()) return;
      steppedAt = undefined;
      if (stays()) step("pushState");
    };
    window.addEventListener("popstate", pop);
    return () => {
      window.removeEventListener("popstate", pop);
    };
  });
}
