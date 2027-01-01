import { useTranslations } from "#translator";
import { ArrowRight } from "lucide-react";
import type { ReactNode } from "react";
import { Icon } from "../../icon";
import { LtrValue } from "../../primitives/ltr-value";
import { VisuallyHidden } from "../../primitives/visually-hidden";
import styles from "./question-figures.module.css";

export interface LargeNumberProps {
  value: string;
  noun: ReactNode;
}

export function LargeNumber({ value, noun }: LargeNumberProps) {
  return (
    <p className={styles.number}>
      <LtrValue className={styles.value}>{value}</LtrValue>{" "}
      <span className={styles.note}>{noun}</span>
    </p>
  );
}

export interface ChangedValueProps {
  from: string;
  to: string;
  fromState?: ReactNode;
  toState?: ReactNode;
  /** The localized comparison when dates or units need a fuller spoken form. */
  announcement?: string;
}

export function ChangedValue({
  from,
  to,
  fromState,
  toState,
  announcement,
}: ChangedValueProps) {
  const t = useTranslations();
  return (
    <div className={styles.comparison}>
      <VisuallyHidden>
        {announcement ??
          t("ui.patterns.statFigure.changedFromTo", { from, to })}
      </VisuallyHidden>
      <div className={styles.change}>
        <div className={styles.old}>
          <LtrValue className={styles.value} aria-hidden="true">
            {from}
          </LtrValue>
          {fromState != null && <div className={styles.note}>{fromState}</div>}
        </div>
        <Icon icon={ArrowRight} className={styles.arrow} />
        <div>
          <LtrValue className={styles.value} aria-hidden="true">
            {to}
          </LtrValue>
          {toState != null && <div className={styles.note}>{toState}</div>}
        </div>
      </div>
    </div>
  );
}

export interface AmountFigureProps {
  /** A formatted amount including its currency or unit. */
  value: string;
  purpose?: ReactNode;
}

export function AmountFigure({ value, purpose }: AmountFigureProps) {
  const digits = value.match(/\p{Nd}/gu)?.length ?? 0;
  return (
    <div className={styles.amount}>
      <LtrValue
        className={styles.value}
        data-wide={digits >= 8 || undefined}
        data-long={digits >= 10 || undefined}
      >
        {value}
      </LtrValue>
      {purpose != null && <div className={styles.note}>{purpose}</div>}
    </div>
  );
}
