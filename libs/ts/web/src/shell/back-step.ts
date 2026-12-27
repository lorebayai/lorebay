"use client";

import { useEffect, useEffectEvent, useReducer, useState } from "react";

const mark = "__lorebayBackStep";
// The address whose entry the mounted step pushed; any other mark is left from a reload or an earlier visit.
let steppedAt: string | undefined;
let leaving: Promise<void> | undefined;
const activeSteps = new Set<symbol>();

function marked(state: unknown) {
  return Boolean((state as Record<string, unknown> | null)?.[mark]);
}

function onStep() {
  return marked(window.history.state);
}

function step(write: "pushState" | "replaceState") {
  window.history[write](
    { ...window.history.state, [mark]: true },
    "",
    window.location.href,
  );
  steppedAt = window.location.href;
}

// Going back from a left-over mark could leave the page, so only the mark goes.
function unmark() {
  const state = window.history.state as Record<string, unknown>;
  window.history.replaceState(
    Object.fromEntries(Object.entries(state).filter(([key]) => key !== mark)),
    "",
    window.location.href,
  );
}

/** Leaves the step's history entry. Await it before a refresh or navigation, which going back would cancel. */
export function leaveBackStep(): Promise<void> {
  const owned = steppedAt === window.location.href;
  steppedAt = undefined;
  if (!leaving && onStep()) {
    if (!owned) unmark();
    else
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
  }
  return leaving ?? Promise.resolve();
}

/** While `open`, adds a history entry so Back calls `back`, which returns whether it stays open. */
export function useBackStep(
  open: boolean,
  enabled: boolean,
  back: () => boolean,
) {
  const active = open && enabled;
  const [stepId] = useState(() => Symbol());
  // The router's own listener may have rendered and marked the entry again; the event still says what was popped.
  const popped = useEffectEvent((event: PopStateEvent) => {
    if (!active || leaving || marked(event.state)) return;
    if (onStep()) unmark();
    steppedAt = undefined;
    if (back()) step("pushState");
  });
  // Added once: a listener replaced while `popstate` is being dispatched never hears it.
  useEffect(() => {
    const pop = (event: PopStateEvent) => {
      popped(event);
    };
    window.addEventListener("popstate", pop);
    return () => {
      window.removeEventListener("popstate", pop);
      activeSteps.delete(stepId);
      if (activeSteps.size === 0) steppedAt = undefined;
    };
  }, [stepId]);
  const [, renderAgain] = useReducer((count: number) => count + 1, 0);
  // Runs on every render: a router refresh rewrites the entry's state without the mark.
  useEffect(() => {
    if (leaving) {
      // Going back lands later, so a step opened meanwhile is taken on the render after it.
      if (active) {
        activeSteps.add(stepId);
        void leaving.then(renderAgain);
      } else {
        activeSteps.delete(stepId);
      }
      return;
    }
    if (!active) {
      activeSteps.delete(stepId);
      if (activeSteps.size === 0) void leaveBackStep();
      return;
    }
    activeSteps.add(stepId);
    if (!onStep())
      step(steppedAt === window.location.href ? "replaceState" : "pushState");
  });
}
