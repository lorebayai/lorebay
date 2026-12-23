"use client";

import { useRouter, useSelectedLayoutSegments } from "next/navigation";
import {
  createContext,
  createElement,
  useCallback,
  useContext,
  type ReactNode,
} from "react";

const InApp = createContext(false);
export const AppNavigateScope = createContext<((href: string) => void) | null>(
  null,
);

export function AppNavigation({ children }: { children: ReactNode }) {
  const [group] = useSelectedLayoutSegments();
  return createElement(InApp.Provider, { value: group === "(app)" }, children);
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
