"use client";

import { createContext, useContext, type RefObject } from "react";
import { OfflineNotice } from "./state-view";

const offlineCopy =
  "You’re offline. Changes are unavailable until you reconnect.";

export const CachedAccountContext = createContext<{
  offline: boolean;
  notice: RefObject<HTMLDivElement | null>;
} | null>(null);

export function CachedAccountNotice({ onRetry }: { onRetry: () => void }) {
  const account = useContext(CachedAccountContext);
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
