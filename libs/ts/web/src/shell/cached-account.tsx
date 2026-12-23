"use client";

import { useTranslations } from "#translator";
import { createContext, useContext, type RefObject } from "react";
import { OfflineNotice } from "./state-view";

export const CachedAccountContext = createContext<{
  offline: boolean;
  notice: RefObject<HTMLDivElement | null>;
} | null>(null);

export function CachedAccountNotice({ onRetry }: { onRetry: () => void }) {
  const account = useContext(CachedAccountContext);
  const offlineCopy = useTranslations()("web.shell.cachedAccount.offline");
  return (
    <div
      ref={account?.notice}
      tabIndex={-1}
      role="group"
      aria-label={offlineCopy}
    >
      <OfflineNotice onRetry={onRetry}>{offlineCopy}</OfflineNotice>
    </div>
  );
}
