"use client";

import { useLayoutEffect, useRef, type ReactNode, type Ref } from "react";
import { Link } from "../../../primitives/link";
import { cx } from "../../../styles/cx";
import styles from "./limit-line.module.css";

export type LimitLineAction =
  | { label: string; onClick: () => void; disabled?: boolean }
  | { confirmation: string };

export type LimitLineProps = {
  figure?: string;
  description: ReactNode;
  consequence: string;
  action?: LimitLineAction;
  end?: ReactNode;
  className?: string;
  ref?: Ref<HTMLDivElement>;
};

export function LimitLine({
  figure,
  description,
  consequence,
  action,
  end,
  className,
  ref,
}: LimitLineProps) {
  const sentence = useRef<HTMLDivElement>(null);
  const invoked = useRef<HTMLElement | null>(null);
  const actionable = action !== undefined && "onClick" in action;

  useLayoutEffect(() => {
    if (actionable) return;
    const trigger = invoked.current;
    invoked.current = null;
    const target = sentence.current;
    if (
      trigger &&
      target &&
      target.ownerDocument.activeElement === target.ownerDocument.body
    ) {
      target.focus({ preventScroll: true });
    }
  }, [actionable]);

  return (
    <div className={cx(styles.line, className)} ref={ref} tabIndex={-1}>
      <div className={styles.sentence} ref={sentence} tabIndex={-1}>
        {figure && (
          <>
            <strong className={styles.figure}>{figure}</strong>
            <span className={styles.separator}> · </span>
          </>
        )}
        {description}
        {action && (
          <span className={styles.action}>
            <span className={styles.separator}> · </span>
            {"onClick" in action ? (
              <Link
                render={<button type="button" disabled={action.disabled} />}
                className={styles.actionButton}
                onBlur={(event) => {
                  if (event.relatedTarget) invoked.current = null;
                }}
                onClick={(event) => {
                  const trigger = event.currentTarget;
                  invoked.current =
                    trigger === trigger.ownerDocument.activeElement
                      ? trigger
                      : null;
                  action.onClick();
                }}
              >
                {action.label}
              </Link>
            ) : (
              <span className={styles.separator} role="status">
                {action.confirmation}
              </span>
            )}
          </span>
        )}
        {end != null && <div className={styles.end}>{end}</div>}
      </div>
      {consequence && <p className={styles.consequence}>{consequence}</p>}
    </div>
  );
}
