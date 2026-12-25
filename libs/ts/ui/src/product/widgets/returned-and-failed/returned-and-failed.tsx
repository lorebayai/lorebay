"use client";

import { useTranslations } from "#translator";
import { useFormats } from "../../../format";
import { Undo2 } from "lucide-react";
import { useState } from "react";
import {
  BarList,
  barListTable,
  type BarListRow,
} from "../../../patterns/bar-list";
import { Figure } from "../../../patterns/figure";
import { StatFigure } from "../../../patterns/stat-figure";
import {
  WidgetFrame,
  type WidgetFrameProps,
  type WidgetFrameSeeAll,
} from "../../../patterns/widget-frame";
import { Tag } from "../../../primitives/tag";
import { cx } from "../../../styles/cx";
import styles from "./returned-and-failed.module.css";

type OutcomeCounts = {
  checksFailed: number;
  resultsReturned: number;
  resultsDeclined: number;
  tasksFailed: number;
};

export interface ReturnedAndFailedRecord {
  id: string;
  spaceId: string;
  /** Omit the goal to place this row under Unfiled. */
  goal?: string;
  /** Nonnegative counts for the latest 30 days and the preceding 30 days. */
  current: number;
  previous: number;
  /** Kind counts for the latest period, such as "1 returned · 1 task failed". */
  kinds?: string;
  /** Kind counts for the latest and preceding 30-day periods. */
  currentKinds?: OutcomeCounts;
  previousKinds?: OutcomeCounts;
  reasons?: readonly string[];
}

export type ReturnedAndFailedOrder = "most-returned-and-failed" | "a-z";

export type ReturnedAndFailedProps = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "loadingPlaceholder" | "seeAll"
> & {
  records: readonly ReturnedAndFailedRecord[];
  /** Saved space IDs which filter the data independently of header scope controls. */
  scopeIds?: readonly string[];
  defaultOrder?: ReturnedAndFailedOrder;
  order?: ReturnedAndFailedOrder;
  onOrderChange?: (order: ReturnedAndFailedOrder) => void;
  seeAll?:
    | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
    | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;
};

const title = "Returned and failed";
const chartName = "Returned and failed per goal";
const emptyMessage = "Nothing returned or failed";
const periods = ["Last 30 days", "30 days before"] as const;
const orders = [
  {
    value: "most-returned-and-failed",
    label: "Most returned and failed first",
  },
  { value: "a-z", label: "A–Z" },
] as const;
const count = new Intl.NumberFormat("en-US");

const kindLabels = [
  ["checksFailed", "check failed", "checks failed"],
  ["resultsReturned", "returned", "returned"],
  ["resultsDeclined", "declined", "declined"],
  ["tasksFailed", "task failed", "tasks failed"],
] as const;

function kindText(kinds: OutcomeCounts) {
  return kindLabels
    .filter(([key]) => kinds[key] > 0)
    .map(([key, single, plural]) => {
      const value = kinds[key];
      return `${count.format(value)} ${value === 1 ? single : plural}`;
    })
    .join(" · ");
}

function compareRecords(
  a: ReturnedAndFailedRecord,
  b: ReturnedAndFailedRecord,
  order: ReturnedAndFailedOrder,
  compare: (first: string, second: string) => number,
) {
  return (
    Number(a.goal == null) - Number(b.goal == null) ||
    (order === "a-z"
      ? compare(a.goal ?? "", b.goal ?? "")
      : b.current - a.current)
  );
}

function goalBar(
  record: ReturnedAndFailedRecord,
  showReasons: boolean,
): BarListRow {
  const reasons = showReasons ? [...new Set(record.reasons)] : [];
  const current = record.currentKinds
    ? kindText(record.currentKinds)
    : record.kinds;
  const previous = record.previousKinds && kindText(record.previousKinds);
  const kinds = [current, previous && `${previous} in the 30 days before`]
    .filter(Boolean)
    .join(" · ");
  return {
    id: record.id,
    label: record.goal ?? "Unfiled",
    value: record.current,
    previousValue: record.previous,
    sublabel: kinds ? `· ${kinds}` : undefined,
    detail: reasons.length
      ? {
          text: `· ${reasons.join(" · ")}`,
          content: reasons.map((reason) => (
            <Tag key={reason} className={styles.reason}>
              {reason}
            </Tag>
          )),
        }
      : undefined,
  };
}

export function ReturnedAndFailed({
  records,
  scopeIds,
  defaultOrder = "most-returned-and-failed",
  order,
  onOrderChange,
  className,
  menu,
  size = "M",
  state,
  seeAll,
  ...frameProps
}: ReturnedAndFailedProps) {
  const t = useTranslations();
  const format = useFormats();
  const [localOrder, setLocalOrder] = useState(defaultOrder);
  const frameOrder = orders.find(({ value }) => value === menu?.order?.value);
  const activeOrder = frameOrder?.value ?? order ?? localOrder;
  const scopedRecords = records.filter(
    ({ spaceId }) => !scopeIds?.length || scopeIds.includes(spaceId),
  );
  const { current, previous } = scopedRecords.reduce(
    (totals, record) => ({
      current: totals.current + record.current,
      previous: totals.previous + record.previous,
    }),
    { current: 0, previous: 0 },
  );
  const ready = state == null || state.kind === "ready";
  const frameState =
    ready && !scopedRecords.length
      ? { kind: "empty" as const, message: emptyMessage }
      : state?.kind === "empty"
        ? { message: emptyMessage, ...state }
        : state?.kind === "loading"
          ? {
              shape: size === "phone" ? ("stat" as const) : ("bars" as const),
              ...state,
            }
          : state;

  let content;
  if (size === "phone") {
    content = (
      <StatFigure
        className={styles.stat}
        name="Returned and failed, last 30 days"
        value={count.format(current)}
        label="returned or failed, last 30 days"
        comparison={`${count.format(previous)} in the 30 days before`}
      />
    );
  } else {
    const rows =
      size === "S"
        ? [
            {
              id: "all",
              label: "All goals",
              value: current,
              previousValue: previous,
            },
          ]
        : scopedRecords
            .sort((a, b) => compareRecords(a, b, activeOrder, format.compare))
            .slice(0, size === "M" ? 5 : 8)
            .map((record) => goalBar(record, size === "L"));
    content = (
      <Figure
        className={styles.figure}
        name="Returned and failed, last 30 days"
        takeaway={`${count.format(current)} returned or failed in 30 days.`}
        continuation={
          current === previous
            ? "The same as the 30 days before."
            : `${count.format(previous)} in the 30 days before.`
        }
        table={barListTable(t, rows, {
          caption: chartName,
          rowColumn: "Goal",
          valueColumn: periods[0],
          legend: periods,
        })}
      >
        <BarList
          name={chartName}
          rows={rows}
          legend={periods}
          rowsClassName={size === "L" ? styles.columns : undefined}
        />
      </Figure>
    );
  }

  return (
    <WidgetFrame
      {...frameProps}
      className={cx(size === "L" && styles.frame, className)}
      title={title}
      icon={Undo2}
      size={size}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orders,
          onChange(value) {
            const next = orders.find((item) => item.value === value)?.value;
            if (next == null) return;
            setLocalOrder(next);
            onOrderChange?.(next);
            menu?.order?.onChange(next);
          },
        },
      }}
      seeAll={seeAll && { ...seeAll, label: "See all in Tasks" }}
      loadingPlaceholder={scopedRecords.length > 0 ? content : undefined}
    >
      {content}
    </WidgetFrame>
  );
}
