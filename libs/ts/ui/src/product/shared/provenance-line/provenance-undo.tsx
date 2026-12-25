"use client";

import { useTranslations } from "#translator";
import { Check } from "lucide-react";
import { useEffectEvent, useLayoutEffect, useRef, type Ref } from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import styles from "./provenance-line.module.css";

const undoDuration = 10_000;

type ProvenanceUndoProps = {
  undoRef?: Ref<HTMLButtonElement>;
  onUndo?: () => void;
  onCommit: () => void;
};

export function ProvenanceUndo({
  undoRef,
  onUndo,
  onCommit,
}: ProvenanceUndoProps) {
  const t = useTranslations();
  const activeHold = useRef<{ deadline: number; settled: boolean }>(undefined);

  function resolve(undoRequested: boolean) {
    const hold = activeHold.current;
    if (!hold || hold.settled) return;
    hold.settled = true;
    if (undoRequested && performance.now() < hold.deadline) onUndo?.();
    else onCommit();
  }

  const commitFromTimer = useEffectEvent(() => {
    resolve(false);
  });

  useLayoutEffect(() => {
    const hold = (activeHold.current ??= {
      deadline: performance.now() + undoDuration,
      settled: false,
    });
    let timer: ReturnType<typeof setTimeout>;
    let cancelled = false;
    function waitForDeadline() {
      if (cancelled || hold.settled) return;
      const remaining = hold.deadline - performance.now();
      if (remaining <= 0) commitFromTimer();
      else timer = setTimeout(waitForDeadline, Math.ceil(remaining));
    }
    waitForDeadline();
    return () => {
      cancelled = true;
      clearTimeout(timer);
    };
  }, []);

  return (
    <div className={styles.undo}>
      <span className={styles.undoMark}>
        <Icon icon={Check} />
      </span>
      <strong>{t("ui.shared.provenanceUndo.takenBack")}</strong>
      <Button
        className={styles.undoButton}
        ref={undoRef}
        type="button"
        variant="ghost"
        size="sm"
        onClick={() => {
          resolve(true);
        }}
      >
        {t("ui.shared.provenanceUndo.undo")}
      </Button>
      <span className={styles.timer} aria-hidden="true">
        <span />
      </span>
    </div>
  );
}
