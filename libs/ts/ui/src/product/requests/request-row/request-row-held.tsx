"use client";

import { useTranslations } from "#translator";
import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import { Check } from "lucide-react";
import {
  useCallback,
  useId,
  type MouseEvent,
  type ReactNode,
  type Ref,
} from "react";
import { Icon } from "../../../icon";
import { Button } from "../../../primitives/button";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { partClassName } from "../../../styles/part-class-name";
import styles from "./request-row.module.css";

export type RequestRowHeldProps = Omit<PartProps<"div">, "children"> & {
  /** The past-tense action, such as "Answered" or "Not me · back to". */
  verb: ReactNode;
  /** What the action applies to, set in bold after the verb. */
  detail?: ReactNode;
  /** `row` for Home and count rows; `line` for Inbox, phone and panels. */
  variant?: "row" | "line";
  /** `sm` draws the 28px check of compact Inbox rows. */
  size?: "md" | "sm";
  /** When the Undo window closes, as a `Date.now()` timestamp. */
  until: number;
  /** Stops the timer where it stands. */
  paused?: boolean;
  onUndo: (event: MouseEvent<HTMLElement>) => void;
  undoRef?: Ref<HTMLButtonElement>;
  /** Undo was pressed and waits for its answer. */
  undoPending?: boolean;
  undoDisabled?: boolean;
  /** The caller reads the row out itself. */
  silent?: boolean;
  undoLabel?: string;
  /** Read after the action by screen readers. */
  undoHint?: string;
};

export function RequestRowHeld({
  verb,
  detail,
  variant = "row",
  size = "md",
  until,
  paused = false,
  onUndo,
  undoRef,
  undoPending,
  undoDisabled,
  silent,
  undoLabel,
  undoHint,
  render,
  className,
  ...props
}: RequestRowHeldProps) {
  const t = useTranslations();
  const label = undoLabel ?? t("ui.requests.requestRowHeld.undo");
  const hint = undoHint ?? t("ui.requests.requestRowHeld.undoHint");
  const textId = useId();
  const syncTimer = useCallback(
    (bar: HTMLSpanElement | null) => {
      const [drain] = bar?.getAnimations() ?? [];
      const duration = drain?.effect?.getComputedTiming().duration;
      if (drain && typeof duration === "number") {
        drain.currentTime = Math.max(0, duration - (until - Date.now()));
      }
    },
    [until],
  );
  return renderElement(
    "div",
    mergeProps(
      {
        className: partClassName(styles.held, className),
        "data-request-held": "",
        "data-variant": variant,
        "data-size": size,
        "data-paused": paused || undefined,
        children: (
          <>
            <span className={styles.check}>
              <Icon icon={Check} />
            </span>
            <p
              id={textId}
              className={styles.heldText}
              role={silent ? undefined : "status"}
            >
              {verb}
              {detail && (
                <>
                  {" "}
                  <strong>{detail}</strong>
                </>
              )}
              <VisuallyHidden>. {hint}</VisuallyHidden>
            </p>
            <Button
              ref={undoRef}
              className={styles.undo}
              size="sm"
              variant="ghost"
              loading={undoPending}
              disabled={undoDisabled}
              aria-describedby={textId}
              onClick={onUndo}
            >
              {label}
            </Button>
            <span className={styles.timer} aria-hidden="true">
              <span ref={syncTimer} />
            </span>
          </>
        ),
      },
      props,
    ),
    render,
  );
}
