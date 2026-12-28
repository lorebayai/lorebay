"use client";

import { useEffect, type ReactNode } from "react";

import { SignOutGuard } from "../../shell/sign-out-guard";
import { useSignOutRedirect } from "../../shell/sign-out-signal";

export function StandaloneNoticeClient({
  webBase,
  reader,
  returnPath,
  reloadOnRestore = false,
  awaitingAction,
  children,
}: {
  webBase: string;
  reader?: string;
  returnPath: string;
  reloadOnRestore?: boolean;
  awaitingAction?: boolean;
  children: ReactNode;
}) {
  const signOut = useSignOutRedirect(webBase, {
    reader,
    returnPath,
    awaitingAction,
  });
  useEffect(() => {
    if (!reloadOnRestore) return;
    // Registered above Activity so bfcache restores still fire after pagehide cleanup.
    const restored = (event: PageTransitionEvent) => {
      if (event.persisted) window.location.reload();
    };
    window.addEventListener("pageshow", restored);
    return () => {
      window.removeEventListener("pageshow", restored);
    };
  }, [reloadOnRestore]);
  return <SignOutGuard state={signOut}>{children}</SignOutGuard>;
}
