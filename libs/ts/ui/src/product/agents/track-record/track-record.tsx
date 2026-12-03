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

const count = new Intl.NumberFormat("en-US");
const percent = new Intl.NumberFormat("en-US", { style: "percent" });
const rateFrom = 5;
const percentFrom = 20;
const maxCells = 40;
const defaultCurrentLabel = "Last 30 days";
const defaultPreviousLabel = "30 days before";

function counted(value: number, noun: string) {
  return `${count.format(value)} ${noun}${value === 1 ? "" : "s"}`;
}

function fewResults(reviewed: number) {
  return `${counted(reviewed, "result")}, too few to rate`;
}

function percentage({ firstTime, reviewed }: TrackRecordWindow) {
  return reviewed >= percentFrom
    ? ` · ${percent.format(firstTime / reviewed)}`
    : "";
}

function lineText(window: TrackRecordWindow) {
  if (!window.reviewed) return "No results yet";
  if (window.reviewed < rateFrom) return fewResults(window.reviewed);
  return `${count.format(window.firstTime)} of ${count.format(window.reviewed)}${percentage(window)} first time`;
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
  label: string;
  bar: boolean;
}) {
  if (!amount) return null;

  const outcome = accepted ? "accepted" : "remaining";
  const description = accepted
    ? "Accepted first time"
    : "Not accepted first time";

  return (
    <FigureMark
      className={styles.segment}
      data-outcome={outcome}
      value={`${period}-${outcome}`}
      label={`${description}, ${label.toLowerCase()}`}
      detail={`${count.format(amount)} of ${count.format(reviewed)}`}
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
  label: string;
  period: "current" | "previous";
  columns: number;
}) {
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
          <strong>{count.format(firstTime)}</strong> of {count.format(reviewed)}
          {percentage(window)}
        </span>
        <small>{label}</small>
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
  return (
    <p className={styles.evidence}>
      <StatusLabel object="review" state={state} />
      <strong>{count.format(current)}</strong>
      {previous !== undefined && (
        <>
          <span aria-hidden="true">·</span>
          <span>{count.format(previous)} before</span>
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
          <strong>{count.format(current.failed.count)}</strong>
          <span>of {counted(current.failed.total, "task")}</span>
        </p>
      )}
      {Array.from(canceledByReason, ([reason, amount]) => (
        <p className={styles.evidence} key={reason}>
          <StatusLabel object="task" state="canceled" />
          <span>
            {count.format(amount)} {reason}
          </span>
        </p>
      ))}
    </div>
  );
}

export function TrackRecord(props: TrackRecordProps) {
  const { current, className } = props;
  if (props.variant === "line") {
    return (
      <span className={cx(styles.inline, className)} data-variant="line">
        {lineText(current)}
      </span>
    );
  }

  const {
    previous,
    currentLabel = defaultCurrentLabel,
    previousLabel = defaultPreviousLabel,
    full,
  } = props;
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
              {currentLabel === defaultCurrentLabel
                ? "No results in the last 30 days"
                : `No results · ${currentLabel}`}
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
      <p className={styles.heading}>Accepted first time</p>
      {few ? (
        <p className={styles.few}>{fewResults(current.reviewed)}</p>
      ) : !empty || previous?.reviewed ? (
        <FigureMarks name="Accepted first time" className={styles.windows}>
          {windows}
        </FigureMarks>
      ) : (
        windows
      )}
      {(!empty || outcomes) && (
        <RecordDetails {...{ current, previous, full }} />
      )}
      {!empty && !previous && (
        <p className={styles.note}>First 30 days, nothing to compare yet</p>
      )}
    </div>
  );
}
