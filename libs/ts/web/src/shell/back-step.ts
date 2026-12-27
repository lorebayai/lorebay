"use client";

import { useEffect, useEffectEvent, useReducer, useState } from "react";

const mark = "__lorebayBackStep";
// The address whose entry the mounted step pushed; any other mark is left from a reload or an earlier visit.
let steppedAt: string | undefined;
let leaving: Promise<boolean> | undefined;
let pendingTarget: string | undefined;
const activeSteps = new Set<symbol>();

function getNavigation(): Navigation | undefined {
  return "navigation" in window ? window.navigation : undefined;
}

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

/** Drops any held multi-page Back destination when the user stays. */
export function clearBackTarget() {
  pendingTarget = undefined;
}

function traverseBack(target: string): Promise<boolean> | undefined {
  const nav = getNavigation();
  if (!nav?.entries().some((entry) => entry.key === target)) return undefined;
  try {
    const promise = (nav.traverseTo(target).finished ?? Promise.resolve()).then(
      () => true,
      () => true,
    );
    void promise.finally(() => {
      leaving = undefined;
    });
    return promise;
  } catch {
    return undefined;
  }
}

/**
 * Leaves the step's history entry. Await it before a refresh or navigation, which going back would cancel.
 * Pass `followTarget` only when discarding from a Back prompt; returns whether it jumped to a chosen entry.
 */
export function leaveBackStep(followTarget = false): Promise<boolean> {
  const target = followTarget ? pendingTarget : undefined;
  pendingTarget = undefined;
  const owned = steppedAt === window.location.href;
  steppedAt = undefined;
  if (!leaving && (onStep() || target)) {
    const jumped = target ? traverseBack(target) : undefined;
    if (jumped) {
      leaving = jumped;
      return jumped;
    }
    if (onStep()) {
      if (!owned) unmark();
      else
        leaving = new Promise((resolve) => {
          window.addEventListener(
            "popstate",
            () => {
              leaving = undefined;
              resolve(false);
            },
            { once: true },
          );
          window.history.back();
        });
    }
  }
  return leaving ?? Promise.resolve(false);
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
  const navigating = useEffectEvent((event: NavigateEvent) => {
    if (!active || leaving || event.defaultPrevented) return;
    if (event.navigationType !== "traverse") return;
    const current = getNavigation()?.currentEntry;
    if (
      !event.cancelable ||
      !current ||
      current.index < 0 ||
      event.destination.index < 0 ||
      current.index - event.destination.index <= 1
    ) {
      pendingTarget = undefined;
      return;
    }
    if (!onStep() || !back()) return;
    pendingTarget = event.destination.key;
    event.preventDefault();
  });
  // Added once: a listener replaced while `popstate` is being dispatched never hears it.
  useEffect(() => {
    const pop = (event: PopStateEvent) => {
      popped(event);
    };
    const navigate = (event: NavigateEvent) => {
      navigating(event);
    };
    const nav = getNavigation();
    window.addEventListener("popstate", pop);
    nav?.addEventListener("navigate", navigate);
    return () => {
      window.removeEventListener("popstate", pop);
      nav?.removeEventListener("navigate", navigate);
      activeSteps.delete(stepId);
      if (activeSteps.size === 0) {
        steppedAt = undefined;
        pendingTarget = undefined;
      }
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
