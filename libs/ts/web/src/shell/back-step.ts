"use client";

import { useEffect, useEffectEvent, useReducer, useState } from "react";

const mark = "__lorebayBackStep";
// The address whose entry the mounted step pushed; any other mark is left from a reload or an earlier visit.
let steppedAt: string | undefined;
let steppedState: Record<string, unknown> | undefined;
let leaving: Promise<void> | undefined;
const activeSteps = new Set<symbol>();

type BrowserNavigateEvent = Event & {
  navigationType: string;
  cancelable: boolean;
  destination: {
    url: string;
    sameDocument: boolean;
    key: string;
    index: number;
  };
};

type BrowserNavigation = EventTarget & {
  currentEntry?: { index: number } | null;
  traverseTo: (key: string) => unknown;
};

function browserNavigation(): BrowserNavigation | undefined {
  const nav = (window as unknown as { navigation?: BrowserNavigation })
    .navigation;
  return nav && typeof nav.traverseTo === "function" ? nav : undefined;
}

function cloneState(state: unknown): Record<string, unknown> {
  return state && typeof state === "object"
    ? { ...(state as Record<string, unknown>) }
    : {};
}

function marked(state: unknown) {
  return Boolean((state as Record<string, unknown> | null)?.[mark]);
}

function onStep() {
  return marked(window.history.state);
}

function step(
  write: "pushState" | "replaceState",
  url = window.location.href,
  baseState: unknown = window.history.state,
) {
  const saved = cloneState(baseState);
  window.history[write]({ ...saved, [mark]: true }, "", url);
  steppedAt = url;
  steppedState = saved;
}

// Going back from a left-over mark could leave the page, so only the mark goes.
function unmark() {
  const state = Object.fromEntries(
    Object.entries(cloneState(window.history.state)).filter(
      ([key]) => key !== mark,
    ),
  );
  window.history.replaceState(state, "", window.location.href);
}

/** Leaves the step's history entry. Await it before a refresh or navigation, which going back would cancel. */
export function leaveBackStep(): Promise<void> {
  const owned = steppedAt === window.location.href;
  steppedAt = undefined;
  steppedState = undefined;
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
  back: (resumeJump?: () => void) => boolean,
) {
  const active = open && enabled;
  const [stepId] = useState(() => Symbol());
  // The router's own listener may have rendered and marked the entry again; the event still says what was popped.
  const popped = useEffectEvent((event: PopStateEvent) => {
    if (!active || leaving || marked(event.state)) return;
    const savedUrl = steppedAt;
    const savedState = steppedState;
    const jumped = savedUrl !== undefined && window.location.href !== savedUrl;
    if (onStep()) unmark();
    steppedAt = undefined;
    steppedState = undefined;
    if (back()) {
      if (jumped) step("pushState", savedUrl, savedState);
      else step("pushState");
    }
  });
  // Runs before the router can replace the view on a multi-step Back jump where supported.
  const navigated = useEffectEvent((event: Event) => {
    if (!active || leaving || steppedAt === undefined) return;
    const navEvent = event as BrowserNavigateEvent;
    const nav = browserNavigation();
    if (
      navEvent.navigationType !== "traverse" ||
      !navEvent.cancelable ||
      !navEvent.destination.sameDocument
    )
      return;
    const currentIndex = nav?.currentEntry?.index;
    const jumpedPastStep =
      currentIndex !== undefined &&
      currentIndex >= 0 &&
      navEvent.destination.index >= 0
        ? navEvent.destination.index < currentIndex - 1
        : navEvent.destination.url !== steppedAt;
    if (!jumpedPastStep) return;
    const key = navEvent.destination.key;
    const stayed = back(() => {
      browserNavigation()?.traverseTo(key);
    });
    if (stayed) event.preventDefault();
  });
  // Added once: a listener replaced while `popstate` is being dispatched never hears it.
  useEffect(() => {
    const pop = (event: PopStateEvent) => {
      popped(event);
    };
    const nav = browserNavigation();
    const onNavigate = (event: Event) => {
      navigated(event);
    };
    window.addEventListener("popstate", pop, true);
    nav?.addEventListener("navigate", onNavigate);
    return () => {
      window.removeEventListener("popstate", pop, true);
      nav?.removeEventListener("navigate", onNavigate);
      activeSteps.delete(stepId);
      if (activeSteps.size === 0) {
        steppedAt = undefined;
        steppedState = undefined;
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
