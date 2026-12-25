"use client";

import { useTranslations } from "#translator";
import { Button } from "@lorebay/ui/button";
import { createContext, useContext, useLayoutEffect } from "react";
import css from "./state-view.module.css";

/** Counts the offline notices on screen, so the frame draws its own only where a page has none. */
export const CountOfflineNotice = createContext<(() => () => void) | null>(
  null,
);

/** True where an offline notice stands for a server that is away, not a browser offline. */
export const ServerAway = createContext(false);

/** What an offline notice with no words of its own says. */
export function OfflineWords() {
  const t = useTranslations();
  return useContext(ServerAway)
    ? t("web.shell.stateView.away", { brand: t("brand") })
    : t("web.shell.stateView.offline");
}

/** The frame's retry while it's offline, for a view that covers the frame's notice. */
export const FrameOfflineRetry = createContext<(() => void) | null>(null);

export function OfflineRetry({ onRetry }: { onRetry?: () => void }) {
  const t = useTranslations();
  const count = useContext(CountOfflineNotice);
  useLayoutEffect(() => count?.(), [count]);

  function reload() {
    window.location.reload();
  }
  return (
    <Button
      className={css.offlineRetry}
      variant="secondary"
      size="sm"
      onClick={onRetry ?? reload}
    >
      {t("web.shell.stateView.tryAgain")}
    </Button>
  );
}
