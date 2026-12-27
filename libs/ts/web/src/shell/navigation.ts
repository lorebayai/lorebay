"use client";

import { useRouter, useSelectedLayoutSegments } from "next/navigation";
import {
  createContext,
  createElement,
  useCallback,
  useContext,
  type ReactNode,
} from "react";

import { installBackStepGuard } from "./back-step";

const InApp = createContext(false);
export const AppNavigateScope = createContext<((href: string) => void) | null>(
  null,
);

export function AppNavigation({ children }: { children: ReactNode }) {
  const [group] = useSelectedLayoutSegments();
  return createElement(InApp.Provider, { value: group === "(app)" }, children);
}

// A download or a stopped load leaves the page open; the person's next input shows it stayed.
const stayedSigns = ["pageshow", "pointerdown", "keydown"];

/** Runs `run` once, at the first sign that a load started from this page left it open. */
export function whenStayed(run: () => void) {
  const once = () => {
    for (const type of stayedSigns)
      window.removeEventListener(type, once, true);
    run();
  };
  for (const type of stayedSigns) window.addEventListener(type, once, true);
}

let noted = 0;
let shown = 0;
let leaving = false;
let held: (() => void) | undefined;

/** Numbers a change the page has to show; any later `refreshPage` covers it. */
export function noteChange(): number {
  return ++noted;
}

/** Refreshes once for the changes noted so far, and waits while a page load is under way. */
export function refreshPage(refresh: () => void, change = noteChange()) {
  if (change <= shown) return;
  if (leaving) {
    held = refresh;
    return;
  }
  shown = noted;
  refresh();
}

function stayed() {
  if (!leaving) return;
  leaving = false;
  const refresh = held;
  held = undefined;
  if (refresh) refreshPage(refresh);
}

// Next can turn a refresh into a load of this page, which would cancel the load the person started.
if (typeof window !== "undefined") {
  installBackStepGuard();
  window.addEventListener("beforeunload", () => {
    leaving = true;
  });
  for (const type of stayedSigns) window.addEventListener(type, stayed, true);
}

export const AppRefreshScope = createContext<(() => void) | null>(null);

/** `router.refresh`, held back while the server can't answer. */
export function useAppRefresh(): () => void {
  const router = useRouter();
  const scoped = useContext(AppRefreshScope);
  return useCallback(() => {
    if (scoped) scoped();
    else router.refresh();
  }, [router, scoped]);
}

export function useAppNavigate(): (href: string) => void {
  const router = useRouter();
  const inApp = useContext(InApp);
  const scoped = useContext(AppNavigateScope);
  return useCallback(
    (href) => {
      if (scoped) scoped(href);
      else if (inApp) router.push(href);
      else window.location.assign(href);
    },
    [inApp, router, scoped],
  );
}
