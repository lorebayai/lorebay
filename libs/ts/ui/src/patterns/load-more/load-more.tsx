"use client";

import { announce } from "@ui-sdk/core";
import { useEffect, useRef } from "react";
import { useTranslations } from "#translator";
import { Button } from "../../primitives/button";
import { Notice } from "../../primitives/notice";
import { cx } from "../../styles/cx";
import styles from "./load-more.module.css";

export type LoadMoreState = "more" | "loading" | "failed" | "end";

export type LoadMoreProps = {
  state: LoadMoreState;
  onLoad: () => void;
  /** Names what loads, such as "Load more events". */
  label: string;
  /** Shown and read while the next page loads, such as "Loading more events". */
  loadingLabel: string;
  /** Says the next page didn't load, such as "Couldn't load more events." */
  failedLabel: string;
  endLabel?: string;
  className?: string;
};

/** Ends a list read in order; it never loads on scroll. */
export function LoadMore({
  state,
  onLoad,
  label,
  loadingLabel,
  failedLabel,
  endLabel,
  className,
}: LoadMoreProps) {
  const t = useTranslations();
  const focused = useRef(false);
  const end = useRef<HTMLParagraphElement>(null);
  const said = useRef<LoadMoreState | undefined>(undefined);
  useEffect(() => {
    // Strict Mode runs effects twice; each entry into a state is read once.
    if (said.current !== state) {
      said.current = state;
      if (state === "loading") announce(loadingLabel);
      if (state === "failed") announce(failedLabel);
    }
    // The button unmounts at the end; keep a keyboard reader's place.
    if (state === "end" && focused.current)
      end.current?.focus({ preventScroll: true });
  }, [state, loadingLabel, failedLabel]);
  return (
    <div
      className={cx(styles.loadMore, className)}
      data-state={state}
      onFocus={() => {
        focused.current = true;
      }}
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget))
          focused.current = false;
      }}
    >
      {state === "end" ? (
        <p ref={end} className={styles.end} tabIndex={-1}>
          {endLabel ?? t("ui.patterns.loadMore.end")}
        </p>
      ) : (
        <>
          <Button
            variant="ghost"
            size="sm"
            className={styles.button}
            loading={state === "loading"}
            loadingLabel={loadingLabel}
            pendingAnnouncement=""
            onClick={onLoad}
          >
            {state === "failed" ? t("ui.patterns.loadMore.tryAgain") : label}
          </Button>
          {state === "failed" && <Notice tone="danger">{failedLabel}</Notice>}
        </>
      )}
    </div>
  );
}
