"use client";

import { announce } from "@ui-sdk/core";
import { createContext, useContext, useEffect, useRef } from "react";
import { useTranslations } from "#translator";
import { Notice, type NoticeProps } from "../../primitives/notice";

/** Re-reads the current page once when a write ends without an answer. */
export const OutcomeRefresh = createContext<(() => void) | null>(null);

export type WriteOutcome = {
  kind: "accepted" | "refused" | "pending" | "unknown" | "failed";
  message?: string;
  /** Offers a full page reload instead of a soft refresh when status cannot be verified. */
  reload?: boolean;
};

export type OutcomeLineProps = Omit<
  NoticeProps,
  "tone" | "variant" | "title" | "action" | "icon" | "children" | "role"
> & {
  /** A pending outcome without a message is a call in flight, which its action's loading state shows. */
  outcome?: WriteOutcome;
  /** Ends a failed line with Try again. */
  onRetry?: () => void;
  /** Overrides the retry button when another action fits the outcome. */
  action?: NoticeProps["action"];
};

const tones = {
  accepted: "success",
  refused: "danger",
  failed: "danger",
  unknown: "warning",
  pending: "stale",
} as const;

/** Says how a write or read ended, inside the form or dialog it answers. */
export function OutcomeLine({
  outcome,
  onRetry,
  action,
  ...props
}: OutcomeLineProps) {
  const t = useTranslations();
  const kind = outcome?.kind;
  const text =
    outcome?.message ||
    (kind === "refused"
      ? t("ui.patterns.outcomeLine.refused")
      : kind === "failed"
        ? t("ui.patterns.outcomeLine.failed")
        : kind === "unknown"
          ? t("ui.patterns.outcomeLine.unknown")
          : undefined);
  const refresh = useContext(OutcomeRefresh);
  const reload = Boolean(outcome?.reload);
  const said = useRef<string | undefined>(undefined);
  const refreshed = useRef<string | undefined>(undefined);
  useEffect(() => {
    const key = kind && text ? `${kind}:${text}` : undefined;
    // Strict Mode runs effects twice; each new outcome is read once.
    if (key === said.current) return;
    said.current = key;
    if (text)
      announce(text, {
        priority:
          kind === "refused" || kind === "failed" ? "assertive" : "polite",
      });
    if (kind === "unknown" && refresh && !reload) {
      if (key !== refreshed.current) {
        refreshed.current = key;
        refresh();
      }
    } else {
      refreshed.current = undefined;
    }
  }, [kind, refresh, reload, text]);
  if (!kind || !text) return null;
  return (
    <Notice
      {...props}
      tone={tones[kind]}
      data-outcome={kind}
      action={
        action ??
        (reload
          ? {
              label: t("ui.patterns.outcomeLine.reloadToSeeIt"),
              onClick: () => {
                window.location.reload();
              },
            }
          : kind === "unknown" && refresh
            ? {
                label: t("ui.patterns.outcomeLine.checkAgain"),
                onClick: refresh,
              }
            : kind === "failed" && onRetry
              ? {
                  label: t("ui.patterns.outcomeLine.tryAgain"),
                  onClick: onRetry,
                }
              : undefined)
      }
    >
      {text}
    </Notice>
  );
}
