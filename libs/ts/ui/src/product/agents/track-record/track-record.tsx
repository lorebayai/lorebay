import { useTranslations } from "#translator";
import { useFormats, type Formats } from "../../../format";
import type { Translate } from "../../../../messages";
import type { CSSProperties } from "react";
import { FigureMark, FigureMarks } from "../../../patterns/figure";
import { cx } from "../../../styles/cx";
import { StatusLabel } from "../../shared/status-label";
import styles from "./track-record.module.css";

export interface TrackRecordWindow {
  /** Counts are nonnegative integers. First-time acceptances are a subset of reviewed results. */
  firstTime: number;
  reviewed: number;
  returned: number;
  declined: number;
}

export interface TrackRecordCurrentWindow extends TrackRecordWindow {
  failed?: { count: number; total: number };
  canceled?: readonly { count: number; reason: string }[];
}

export type TrackRecordProps = {
  /** The caller supplies only records the viewer may read as the agent's sponsor. */
  current: TrackRecordCurrentWindow;
  className?: string;
} & (
  | { variant: "line" }
  | {
      variant?: "cells";
      previous?: TrackRecordWindow | null;
      currentLabel?: string;
      previousLabel?: string;
      full?: boolean;
    }
);

const rateFrom = 5;
const percentFrom = 20;
const maxCells = 40;
function fewResults(t: Translate, reviewed: number) {
  return t("ui.agents.trackRecord.few", { count: reviewed });
}

function percentValues(
  { firstTime, reviewed }: TrackRecordWindow,
  format: Formats,
) {
  return reviewed >= percentFrom
    ? { hasPercent: "yes", percent: format.percent(firstTime / reviewed) }
    : { hasPercent: "no", percent: "" };
}

function lineText(t: Translate, format: Formats, window: TrackRecordWindow) {
  if (!window.reviewed) return t("ui.agents.trackRecord.empty");
  if (window.reviewed < rateFrom) return fewResults(t, window.reviewed);
  return t("ui.agents.trackRecord.line", {
    first: window.firstTime,
    reviewed: window.reviewed,
    ...percentValues(window, format),
  });
}

function WindowSegment({
  accepted,
  amount,
  reviewed,
  period,
  label,
  bar,
}: {
  accepted: boolean;
  amount: number;
  reviewed: number;
  period: "current" | "previous";
  label?: string;
  bar: boolean;
}) {
  const t = useTranslations();
  if (!amount) return null;

  const outcome = accepted ? "accepted" : "remaining";
  return (
    <FigureMark
      className={styles.segment}
      data-outcome={outcome}
      value={`${period}-${outcome}`}
      label={t("ui.agents.trackRecord.segment", {
        accepted: accepted ? "yes" : "no",
        period: label === undefined ? period : "custom",
        label: label ?? "",
      })}
      detail={t("ui.agents.trackRecord.fraction", { amount, reviewed })}
      style={
        bar ? { flexGrow: amount } : { gridColumn: `span ${String(amount)}` }
      }
    >
      <span className={styles.paint} data-figure-anchor="" aria-hidden="true">
        {!bar &&
          Array.from({ length: amount }, (_, index) => (
            <span className={styles.cell} key={index} />
          ))}
      </span>
    </FigureMark>
  );
}

function WindowRow({
  window,
  label,
  period,
  columns,
}: {
  window: TrackRecordWindow;
  label?: string;
  period: "current" | "previous";
  columns: number;
}) {
  const t = useTranslations();
  const format = useFormats();
  const { firstTime, reviewed } = window;
  const bar = columns > maxCells;
  return (
    <div
      className={styles.window}
      data-period={period}
      data-size={bar ? "bar" : "cells"}
    >
      {reviewed > 0 && (
        <div
          className={bar ? styles.bar : styles.cells}
          style={bar ? undefined : ({ "--columns": columns } as CSSProperties)}
        >
          <WindowSegment
            accepted
            amount={firstTime}
            reviewed={reviewed}
            period={period}
            label={label}
            bar={bar}
          />
          <WindowSegment
            accepted={false}
            amount={reviewed - firstTime}
            reviewed={reviewed}
            period={period}
            label={label}
            bar={bar}
          />
        </div>
      )}
      <p className={styles.fraction}>
        <span>
          {t.rich("ui.agents.trackRecord.fractionWithPercent", {
            first: firstTime,
            reviewed,
            ...percentValues(window, format),
            strong: (chunks) => <strong>{chunks}</strong>,
          })}
        </span>
        <small>
          {label ??
            (period === "current"
              ? t("ui.agents.trackRecord.currentPeriod")
              : t("ui.agents.trackRecord.previousPeriod"))}
        </small>
      </p>
    </div>
  );
}

function ReviewLine({
  state,
  current,
  previous,
}: {
  state: "returned" | "declined";
  current: number;
  previous?: number;
}) {
  const t = useTranslations();
  const format = useFormats();
  return (
    <p className={styles.evidence}>
      <StatusLabel object="review" state={state} />
      <strong>{format.number(current)}</strong>
      {previous !== undefined && (
        <>
          <span aria-hidden="true">·</span>
          <span>{t("ui.agents.trackRecord.before", { count: previous })}</span>
        </>
      )}
    </p>
  );
}

function RecordDetails({
  current,
  previous,
  full,
}: {
  current: TrackRecordCurrentWindow;
  previous?: TrackRecordWindow | null;
  full?: boolean;
}) {
  const t = useTranslations();
  const format = useFormats();
  const canceledByReason = new Map<string, number>();
  if (full && current.canceled) {
    for (const { count: amount, reason } of current.canceled) {
      canceledByReason.set(
        reason,
        (canceledByReason.get(reason) ?? 0) + amount,
      );
    }
  }

  return (
    <div className={styles.details}>
      <ReviewLine
        state="returned"
        current={current.returned}
        previous={previous?.returned}
      />
      <ReviewLine
        state="declined"
        current={current.declined}
        previous={previous?.declined}
      />
      {full && current.failed && (
        <p className={styles.evidence}>
          <StatusLabel object="task" state="failed" />
          <strong>{format.number(current.failed.count)}</strong>
          <span>
            {t("ui.agents.trackRecord.failedTotal", {
              count: current.failed.total,
            })}
          </span>
        </p>
      )}
      {Array.from(canceledByReason, ([reason, amount]) => (
        <p className={styles.evidence} key={reason}>
          <StatusLabel object="task" state="canceled" />
          <span>
            {t("ui.agents.trackRecord.reason", {
              count: amount,
              reason: `\u2068${reason}\u2069`,
            })}
          </span>
        </p>
      ))}
    </div>
  );
}

export function TrackRecord(props: TrackRecordProps) {
  const t = useTranslations();
  const format = useFormats();
  const { current, className } = props;
  if (props.variant === "line") {
    return (
      <span className={cx(styles.inline, className)} data-variant="line">
        {lineText(t, format, current)}
      </span>
    );
  }

  const { previous, currentLabel, previousLabel, full } = props;
  const empty = current.reviewed === 0;
  const outcomes =
    full === true &&
    (current.failed !== undefined || !!current.canceled?.length);
  const few = !empty && current.reviewed < rateFrom;
  const columns = Math.max(current.reviewed, previous?.reviewed ?? 0);
  const windows = (
    <>
      {empty ? (
        outcomes ? null : (
          <div className={styles.window}>
            <div className={styles.draft} aria-hidden="true">
              {Array.from({ length: rateFrom }, (_, index) => (
                <span className={styles.cell} key={index} />
              ))}
            </div>
            <p className={styles.empty}>
              {currentLabel === undefined
                ? t("ui.agents.trackRecord.emptyDefault")
                : t("ui.agents.trackRecord.emptyPeriod", {
                    period: currentLabel,
                  })}
            </p>
          </div>
        )
      ) : (
        <WindowRow
          window={current}
          period="current"
          label={currentLabel}
          columns={columns}
        />
      )}
      {previous && (!empty || previous.reviewed > 0) && (
        <WindowRow
          window={previous}
          period="previous"
          label={previousLabel}
          columns={columns}
        />
      )}
    </>
  );

  return (
    <div className={cx(styles.record, className)} data-variant="cells">
      <p className={styles.heading}>
        {t("ui.agents.trackRecord.acceptedFirstTime")}
      </p>
      {few ? (
        <p className={styles.few}>{fewResults(t, current.reviewed)}</p>
      ) : !empty || previous?.reviewed ? (
        <FigureMarks
          name={t("ui.agents.trackRecord.acceptedFirstTime")}
          className={styles.windows}
        >
          {windows}
        </FigureMarks>
      ) : (
        windows
      )}
      {(!empty || outcomes) && (
        <RecordDetails {...{ current, previous, full }} />
      )}
      {!empty && !previous && (
        <p className={styles.note}>
          {t("ui.agents.trackRecord.first30DaysNothingTo")}
        </p>
      )}
    </div>
  );
}
