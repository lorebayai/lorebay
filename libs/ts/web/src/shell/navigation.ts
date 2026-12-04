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

export function AppNavigation({ children }: { children: ReactNode }) {
  const [group] = useSelectedLayoutSegments();
  return createElement(InApp.Provider, { value: group === "(app)" }, children);
}

export function useAppNavigate(): (href: string) => void {
  const router = useRouter();
  const inApp = useContext(InApp);
  return useCallback(
    (href) => {
      if (inApp) router.push(href);
      else window.location.assign(href);
    },
    [inApp, router],
  );
}
