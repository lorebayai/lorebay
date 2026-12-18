"use client";

import { announce } from "@ui-sdk/core";
import { useEffect, useRef } from "react";
import { Notice, type NoticeProps } from "../../primitives/notice";

export type WriteOutcome = {
  kind: "refused" | "pending" | "unknown" | "failed";
  message?: string;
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
  refused: "danger",
  failed: "danger",
  unknown: "warning",
  pending: "stale",
} as const;

const defaults = {
  refused: "The change was refused.",
  failed: "Couldn't load this.",
  unknown: "No answer came back. Reload to see if it saved.",
};

/** Says how a write or read ended, inside the form or dialog it answers. */
export function OutcomeLine({
  outcome,
  onRetry,
  action,
  ...props
}: OutcomeLineProps) {
  const kind = outcome?.kind;
  const text =
    outcome?.message ||
    (kind && kind !== "pending" ? defaults[kind] : undefined);
  const said = useRef<string | undefined>(undefined);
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
  }, [kind, text]);
  if (!kind || !text) return null;
  return (
    <Notice
      {...props}
      tone={tones[kind]}
      data-outcome={kind}
      action={
        action ??
        (kind === "failed" && onRetry
          ? { label: "Try again", onClick: onRetry }
          : undefined)
      }
    >
      {text}
    </Notice>
  );
}
