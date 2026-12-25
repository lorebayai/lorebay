"use client";

import { useTranslations } from "#translator";
import { Banner } from "@lorebay/ui/banner";
import { useState } from "react";
import css from "./lost-access-banner.module.css";

export function clearLostAccessParams() {
  if (typeof window === "undefined") return;
  const current = new URL(window.location.href);
  let changed = false;
  for (const key of ["notice", "org", "lost"]) {
    if (current.searchParams.has(key)) {
      current.searchParams.delete(key);
      changed = true;
    }
  }
  if (changed) {
    window.history.replaceState(window.history.state, "", current.href);
  }
}

export function LostAccessBanner({
  message,
  onDismiss,
  dismissFocusTarget,
}: {
  message?: string;
  onDismiss?: () => void;
  dismissFocusTarget?: () => HTMLElement | null;
}) {
  const t = useTranslations();
  const [fallbackFocus] = useState(() => () => null);
  return (
    <Banner
      tone="info"
      titleElement="span"
      title={message ?? t("web.shell.stateView.lostAccessFallback")}
      className={css.banner}
      dismissLabel={t("web.shell.stateView.lostAccessClose")}
      dismissedAnnouncement={t("web.shell.stateView.lostAccessDismissed")}
      dismissFocusTarget={dismissFocusTarget ?? fallbackFocus}
      onDismiss={() => {
        clearLostAccessParams();
        onDismiss?.();
      }}
      data-lost-access-notice=""
    />
  );
}
