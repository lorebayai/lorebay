"use client";

import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { useFormats } from "../../../format";
import { Undo2 } from "lucide-react";
import { useState, type MouseEvent } from "react";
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

export type AgentOutcomeCounts = {
  resultsReturned: number;
  resultsDeclined: number;
  tasksFailed: number;
  tasksCanceled: number;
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

export interface ReturnedAndFailedAgentRecord {
  id: string;
  agent: string;
  agentHref?: string;
  /** Nonnegative counts for the latest 30 days. */
  current: number;
  /** Absent when the agent was created after the current 30-day window began. */
  previous?: number;
  currentKinds?: AgentOutcomeCounts;
  previousKinds?: AgentOutcomeCounts;
}

export type ReturnedAndFailedOrder = "most-returned-and-failed" | "a-z";

type FrameBase = Omit<
  WidgetFrameProps,
  "title" | "icon" | "children" | "footer" | "loadingPlaceholder" | "seeAll"
>;

export type ReturnedAndFailedGoalProps = FrameBase & {
  subject?: "goals";
  records: readonly ReturnedAndFailedRecord[];
  /** Saved space IDs which filter the data independently of header scope controls. */
  scopeIds?: readonly string[];
  defaultOrder?: ReturnedAndFailedOrder;
  order?: ReturnedAndFailedOrder;
  onOrderChange?: (order: ReturnedAndFailedOrder) => void;
  seeAll?:
    | Omit<Extract<WidgetFrameSeeAll, { href: string }>, "label">
    | Omit<Extract<WidgetFrameSeeAll, { onClick: () => void }>, "label">;
  /** Show the per-goal breakdown and order menu in the opened panel. */
  full?: boolean;
};

export type ReturnedAndFailedAgentProps = FrameBase & {
  subject: "agents";
  records: readonly ReturnedAndFailedAgentRecord[];
  onNavigateAgent?: (
    href: string,
    event: MouseEvent<HTMLAnchorElement>,
  ) => void;
};

export type ReturnedAndFailedProps =
  ReturnedAndFailedGoalProps | ReturnedAndFailedAgentProps;

const orderValues = ["most-returned-and-failed", "a-z"] as const;

const agentKindKeys = [
  ["resultsReturned", "ui.widgets.returnedAndFailed.resultsReturned"],
  ["resultsDeclined", "ui.widgets.returnedAndFailed.resultsDeclined"],
  ["tasksFailed", "ui.widgets.returnedAndFailed.tasksFailed"],
  ["tasksCanceled", "ui.widgets.returnedAndFailed.tasksCanceled"],
] as const;

function agentKindText(t: Translate, kinds: AgentOutcomeCounts) {
  return agentKindKeys
    .filter(([key]) => kinds[key] > 0)
    .map(([key, message]) => t(message, { count: kinds[key] }))
    .join(" · ");
}

function agentBar(
  t: Translate,
  record: ReturnedAndFailedAgentRecord,
  onNavigateAgent?: ReturnedAndFailedAgentProps["onNavigateAgent"],
): BarListRow {
  const current = record.currentKinds && agentKindText(t, record.currentKinds);
  const previous =
    record.previousKinds && agentKindText(t, record.previousKinds);
  const kinds = [
    current,
    previous &&
      t("ui.widgets.returnedAndFailed.kindsInDaysBefore", { kinds: previous }),
  ]
    .filter(Boolean)
    .join(" · ");
  const href = record.agentHref;
  return {
    id: record.id,
    label: record.agent,
    href,
    onNavigate:
      href && onNavigateAgent
        ? (event) => {
            onNavigateAgent(href, event);
          }
        : undefined,
    value: record.current,
    previousValue: record.previous ?? null,
    sublabel: kinds ? `· ${kinds}` : undefined,
  };
}

function ReturnedAndFailedAgents({
  records,
  onNavigateAgent,
  className,
  menu,
  size = "M",
  state,
  ...frameProps
}: Omit<ReturnedAndFailedAgentProps, "subject">) {
  const t = useTranslations();
  const format = useFormats();
  const title = t("ui.widgets.returnedAndFailed.title");
  const chartName = t("ui.widgets.returnedAndFailed.chartNameAgents");
  const emptyMessage = t("ui.widgets.returnedAndFailed.agentsEmpty");
  const periods = [
    t("ui.widgets.last30Days"),
    t("ui.widgets.returnedAndFailed.daysBefore"),
  ] as const;
  const { current, previous, hasPrevious, hasAny } = records.reduce(
    (totals, record) => {
      const prev = record.previous;
      return {
        current: totals.current + record.current,
        previous: totals.previous + (prev ?? 0),
        hasPrevious: totals.hasPrevious || prev !== undefined,
        hasAny: totals.hasAny || record.current > 0 || (prev ?? 0) > 0,
      };
    },
    { current: 0, previous: 0, hasPrevious: false, hasAny: false },
  );
  const ready = state == null || state.kind === "ready";
  const frameState =
    ready && !hasAny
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
  const figureName = t("ui.widgets.returnedAndFailed.agentsFigureName");
  if (size === "phone") {
    content = (
      <StatFigure
        className={styles.stat}
        name={figureName}
        value={format.number(current)}
        label={t("ui.widgets.returnedAndFailed.agentsStatLabel", {
          count: current,
        })}
        comparison={
          hasPrevious
            ? t("ui.widgets.returnedAndFailed.countInDaysBefore", {
                count: previous,
              })
            : t("ui.widgets.returnedAndFailed.noDaysBefore")
        }
      />
    );
  } else {
    const rows = records.map((record) => agentBar(t, record, onNavigateAgent));
    const continuation = !hasPrevious
      ? t("ui.widgets.returnedAndFailed.noDaysBefore")
      : current === previous
        ? t("ui.widgets.returnedAndFailed.sameAsBefore")
        : t("ui.widgets.returnedAndFailed.countInDaysBeforePeriod", {
            count: previous,
          });
    content = (
      <Figure
        className={styles.figure}
        name={figureName}
        takeaway={t("ui.widgets.returnedAndFailed.agentsTotalIn30Days", {
          count: current,
        })}
        continuation={continuation}
        table={barListTable(t, rows, {
          caption: chartName,
          rowColumn: t("ui.widgets.returnedAndFailed.agentColumn"),
          valueColumn: periods[0],
          legend: periods,
        })}
      >
        <BarList name={chartName} rows={rows} legend={periods} />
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
      menu={menu}
      footer={
        hasAny && size !== "phone" ? (
          <p className={styles.note}>
            {t("ui.widgets.returnedAndFailed.agentsNote")}
          </p>
        ) : undefined
      }
      loadingPlaceholder={hasAny ? content : undefined}
    >
      {content}
    </WidgetFrame>
  );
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

const kindKeys = [
  ["checksFailed", "ui.widgets.returnedAndFailed.checksFailed"],
  ["resultsReturned", "ui.widgets.returnedAndFailed.resultsReturned"],
  ["resultsDeclined", "ui.widgets.returnedAndFailed.resultsDeclined"],
  ["tasksFailed", "ui.widgets.returnedAndFailed.tasksFailed"],
] as const;

function kindText(t: Translate, kinds: OutcomeCounts) {
  return kindKeys
    .filter(([key]) => kinds[key] > 0)
    .map(([key, message]) => t(message, { count: kinds[key] }))
    .join(" · ");
}

function goalBar(t: Translate, record: ReturnedAndFailedRecord): BarListRow {
  const current = record.currentKinds
    ? kindText(t, record.currentKinds)
    : record.kinds;
  const previous = record.previousKinds && kindText(t, record.previousKinds);
  const kinds = [
    current,
    previous &&
      t("ui.widgets.returnedAndFailed.kindsInDaysBefore", { kinds: previous }),
  ]
    .filter(Boolean)
    .join(" · ");
  const reasons = record.reasons ? [...new Set(record.reasons)] : [];
  return {
    id: record.id,
    label: record.goal ?? t("ui.widgets.atWorkNow.unfiled"),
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

function ReturnedAndFailedGoals({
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
  full = false,
  ...frameProps
}: Omit<ReturnedAndFailedGoalProps, "subject">) {
  const t = useTranslations();
  const format = useFormats();
  const title = t("ui.widgets.returnedAndFailed.title");
  const chartName = t("ui.widgets.returnedAndFailed.chartName");
  const emptyMessage = t("ui.widgets.returnedAndFailed.empty");
  const periods = [
    t("ui.widgets.last30Days"),
    t("ui.widgets.returnedAndFailed.daysBefore"),
  ] as const;
  const orders = [
    {
      value: orderValues[0],
      label: t("ui.widgets.returnedAndFailed.orderMostFirst"),
    },
    {
      value: orderValues[1],
      label: t("ui.widgets.returnedAndFailed.orderAZ"),
    },
  ] as const;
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
  const figureName = t("ui.widgets.returnedAndFailed.figureName");
  if (size === "phone" && !full) {
    content = (
      <StatFigure
        className={styles.stat}
        name={figureName}
        value={format.number(current)}
        label={t("ui.widgets.returnedAndFailed.statLabel", { count: current })}
        comparison={t("ui.widgets.returnedAndFailed.countInDaysBefore", {
          count: previous,
        })}
      />
    );
  } else {
    const rows =
      full && (size === "phone" || size !== "S")
        ? [...scopedRecords]
            .sort((a, b) => compareRecords(a, b, activeOrder, format.compare))
            .map((record) => goalBar(t, record))
        : [
            {
              id: "all",
              label: t("ui.widgets.returnedAndFailed.allGoals"),
              value: current,
              previousValue: previous,
            },
          ];
    content = (
      <Figure
        className={styles.figure}
        name={figureName}
        takeaway={t("ui.widgets.returnedAndFailed.totalIn30Days", {
          count: current,
        })}
        continuation={
          current === previous
            ? t("ui.widgets.returnedAndFailed.sameAsBefore")
            : t("ui.widgets.returnedAndFailed.countInDaysBeforePeriod", {
                count: previous,
              })
        }
        table={barListTable(t, rows, {
          caption: chartName,
          rowColumn: t("ui.widgets.kinds.goal"),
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
      menu={
        full && scopedRecords.length > 1
          ? {
              ...menu,
              order: {
                value: activeOrder,
                options: orders,
                onChange(value) {
                  const next = orders.find(
                    (item) => item.value === value,
                  )?.value;
                  if (next == null) return;
                  setLocalOrder(next);
                  onOrderChange?.(next);
                  menu?.order?.onChange(next);
                },
              },
            }
          : menu
      }
      seeAll={
        !full && seeAll
          ? {
              ...seeAll,
              label: t("ui.widgets.returnedAndFailed.seeAll"),
            }
          : undefined
      }
      loadingPlaceholder={scopedRecords.length > 0 ? content : undefined}
    >
      {content}
    </WidgetFrame>
  );
}

export function ReturnedAndFailed(props: ReturnedAndFailedProps) {
  if (props.subject === "agents") {
    const rest = { ...props };
    Reflect.deleteProperty(rest, "subject");
    return <ReturnedAndFailedAgents {...rest} />;
  }
  const rest = { ...props };
  Reflect.deleteProperty(rest, "subject");
  return <ReturnedAndFailedGoals {...rest} />;
}
