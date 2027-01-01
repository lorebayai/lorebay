import { useTranslations } from "#translator";
import { Check } from "lucide-react";
import { useId, type ReactNode } from "react";
import { useFormats } from "../../../format";
import { Icon } from "../../../icon";
import {
  Disclosure,
  DisclosurePanel,
  DisclosureTrigger,
} from "../../../primitives/disclosure";
import { LtrValue } from "../../../primitives/ltr-value";
import { Meter, MeterIndicator, MeterTrack } from "../../../primitives/meter";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import styles from "./check-summary.module.css";

export interface CheckProgressProps {
  done: number;
  total: number;
  noun: ReactNode;
  status?: ReactNode;
  meta?: ReactNode;
  animate?: boolean;
}

export function CheckProgress({
  done,
  total,
  noun,
  status,
  meta,
  animate = true,
}: CheckProgressProps) {
  const t = useTranslations();
  const { number } = useFormats();
  const labelId = useId();
  const count = {
    done: number(done),
    total: number(total),
  };

  return (
    <div className={styles.progress}>
      <div className={styles.progressLine}>
        <p className={styles.progressCount}>
          <span className={styles.count} aria-hidden="true" dir="auto">
            {t.rich("ui.goalChecks.checkSummary.count", {
              ...count,
              n: (value) => <LtrValue>{value}</LtrValue>,
            })}
          </span>
          <span id={labelId} className={styles.noun}>
            {noun}
          </span>
        </p>
        {status}
      </div>
      <Meter
        presentation="goal"
        animate={animate}
        max={Math.max(1, total)}
        value={done}
        aria-labelledby={labelId}
        aria-valuetext={t.markup("ui.goalChecks.checkSummary.count", {
          ...count,
          n: (value) => value,
        })}
      >
        <MeterTrack>
          <MeterIndicator />
        </MeterTrack>
      </Meter>
      {meta != null && <div className={styles.noun}>{meta}</div>}
    </div>
  );
}

export interface CheckPlainRowProps {
  mark: "done" | "waiting" | "failed" | "open";
  label: ReactNode;
  state?: ReactNode;
  active?: boolean;
  onSelect?: () => void;
}

export function CheckPlainRow({
  mark,
  label,
  state,
  active,
  onSelect,
}: CheckPlainRowProps) {
  const t = useTranslations();
  const fallback = {
    done: () => t("ui.goalChecks.checkSummary.passed"),
    waiting: () => t("ui.goalChecks.checkSummary.waiting"),
    failed: () => t("ui.goalChecks.checkSummary.failed"),
    open: () => t("ui.goalChecks.checkSummary.open"),
  };
  const contents = (
    <>
      <span className={styles.mark} aria-hidden="true">
        {mark === "done" && <Icon icon={Check} />}
      </span>
      <bdi className={styles.name}>{label}</bdi>
      {state != null || mark === "waiting" || mark === "failed" ? (
        <span className={styles.state}>{state ?? fallback[mark]()}</span>
      ) : (
        <VisuallyHidden>{fallback[mark]()}</VisuallyHidden>
      )}
    </>
  );

  return (
    <li className={styles.item} data-mark={mark}>
      {onSelect ? (
        <button
          type="button"
          className={styles.row}
          aria-current={active || undefined}
          onClick={onSelect}
        >
          {contents}
        </button>
      ) : (
        <div className={styles.row}>{contents}</div>
      )}
    </li>
  );
}

export interface CheckPlainListProps {
  children: ReactNode;
  passedFold?: {
    count: number;
    children: ReactNode;
    defaultOpen?: boolean;
  };
}

export function CheckPlainList({ children, passedFold }: CheckPlainListProps) {
  const t = useTranslations();
  const { number } = useFormats();
  return (
    <div>
      <ul className={styles.list} role="list">
        {children}
      </ul>
      {passedFold && (
        <Disclosure defaultOpen={passedFold.defaultOpen}>
          <DisclosureTrigger className={styles.passed} variant="detail">
            {t.rich("ui.goalChecks.checkSummary.passedFold", {
              count: number(passedFold.count),
              n: (value) => <LtrValue>{value}</LtrValue>,
            })}
          </DisclosureTrigger>
          <DisclosurePanel>
            <ul className={styles.list} role="list">
              {passedFold.children}
            </ul>
          </DisclosurePanel>
        </Disclosure>
      )}
    </div>
  );
}

export interface CheckWithOpenProps {
  progress?: ReactNode;
  list: ReactNode;
  open: ReactNode;
}

export function CheckWithOpen({ progress, list, open }: CheckWithOpenProps) {
  return (
    <div className={styles.layout}>
      <div
        className={styles.columns}
        data-progress={progress != null || undefined}
      >
        {progress != null && <div className={styles.summary}>{progress}</div>}
        <div className={styles.open}>{open}</div>
        <div className={styles.checks}>{list}</div>
      </div>
    </div>
  );
}
