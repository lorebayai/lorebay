"use client";

import type { ReactNode } from "react";

import { SignOutGuard } from "../../shell/sign-out-guard";
import { useSignOutRedirect } from "../../shell/sign-out-signal";

export function StandaloneNoticeClient({
  webBase,
  reader,
  returnPath,
  children,
}: {
  webBase: string;
  reader?: string;
  returnPath: string;
  children: ReactNode;
}) {
  const signOut = useSignOutRedirect(webBase, { reader, returnPath });
  return <SignOutGuard state={signOut}>{children}</SignOutGuard>;
}
