import {
  mergeProps,
  renderElement,
  type PartProps,
} from "@ui-sdk/react/primitive";
import type { ReactNode } from "react";
import { useTranslations } from "#translator";
import { useFormats } from "../../format";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import { partClassName } from "../../styles/part-class-name";
import styles from "./steps.module.css";

export type StepState = "done" | "current" | "pending";

export type Step = {
  id: string;
  state: StepState;
  title: ReactNode;
  status?: ReactNode;
  children?: ReactNode;
};

export type StepsProps = Omit<PartProps<"ol">, "children"> & {
  steps: readonly Step[];
  /** Announced on a done step without a status. */
  doneLabel?: string;
};

export function Steps({
  steps,
  doneLabel,
  className,
  render,
  ...props
}: StepsProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const resolvedDoneLabel = doneLabel ?? t("ui.patterns.steps.done");
  return renderElement(
    "ol",
    mergeProps(
      {
        className: partClassName(styles.list, className),
        role: "list",
        children: steps.map(({ id, state, title, status, children }, index) => (
          <li
            key={id}
            className={styles.step}
            data-state={state}
            aria-current={state === "current" ? "step" : undefined}
          >
            <span className={styles.marker} aria-hidden="true">
              {number(index + 1, { useGrouping: false })}
            </span>
            <div className={styles.heading}>
              <div className={styles.title}>
                {title}
                {status != null && <> {status}</>}
              </div>
              {state === "done" && status == null && (
                <VisuallyHidden>{resolvedDoneLabel}</VisuallyHidden>
              )}
            </div>
            {children != null && <div className={styles.body}>{children}</div>}
          </li>
        )),
      },
      props,
    ),
    render,
  );
}

export function StepProgress({
  step,
  total,
  id,
}: {
  step: number;
  total: number;
  id?: string;
}) {
  const t = useTranslations();
  return (
    <div className={styles.progress} id={id}>
      <VisuallyHidden>
        {t("ui.patterns.steps.progress", { step, total })}
      </VisuallyHidden>
      {Array.from({ length: total }, (_, index) => (
        <span
          key={index}
          aria-hidden="true"
          data-filled={index < step || undefined}
        />
      ))}
    </div>
  );
}
