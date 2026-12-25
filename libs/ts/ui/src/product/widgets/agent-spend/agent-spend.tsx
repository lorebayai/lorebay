"use client";

import { useTranslations } from "#translator";
import { ChevronRight, Coins } from "lucide-react";
import { useState } from "react";
import { Icon } from "../../../icon";
import {
  BarSeries,
  barSeriesTable,
  type BarSeriesPoint,
} from "../../../patterns/bar-series";
import { Figure, type FigureTableData } from "../../../patterns/figure";
import { StatFigure } from "../../../patterns/stat-figure";
import {
  WidgetFrame,
  type WidgetFrameProps,
} from "../../../patterns/widget-frame";
import { Button } from "../../../primitives/button";
import { MeterGauge } from "../../../primitives/meter";
import {
  SpendFigure,
  type SpendFigureAgent,
  type SpendReport,
} from "../../agents/spend-figure";
import { AgentMark } from "../../shared/agent-mark";
import styles from "./agent-spend.module.css";

export interface AgentSpendDay {
  /** ISO calendar date in the reader's time zone. */
  id: string;
  label: string;
}

export interface AgentSpendInterval {
  /** Stable within its spend record. */
  id: string;
  /** Vendor-reported USD that cannot be allocated to a single day. */
  amount: number;
  /** Endpoints already resolved to the reader's time zone, such as Mon 4:00 PM. */
  from: { dayId: AgentSpendDay["id"]; label: string };
  /** Last touched local day and actual end label, which can name the next day at 12:00 AM. Omit for "since" through today. */
  to?: { dayId: AgentSpendDay["id"]; label: string };
}

type ReportedSpend = Extract<SpendReport, { kind: "reported" }>;

export type AgentSpendRecord = {
  id: string;
  spaceId: string;
  agent: SpendFigureAgent;
  agentHref?: string;
  /** Vendor-reported USD by day ID, excluding today's report. */
  dailyAmounts?: Readonly<Record<string, number>>;
  /** Historical day IDs whose reported amounts cover only part of the day. */
  incompleteDayIds?: readonly AgentSpendDay["id"][];
  /** Known USD intervals shown where they overlap the supplied reader-local day window. */
  knownIntervals?: readonly AgentSpendInterval[];
} & (
  | ({
      reportAgeMinutes: number;
    } & (
      | {
          report: ReportedSpend & { amountPeriod?: never };
          todayAmount?: never;
        }
      | {
          report: ReportedSpend & { amountPeriod: "cumulative" };
          /** USD allocated to today, including a known zero. */
          todayAmount: number;
        }
    ))
  | { report: Extract<SpendReport, { kind: "subscription" }> }
  | {
      report: Extract<SpendReport, { kind: "stopped" }>;
      /** The date of the last report, even when it precedes the chart. */
      lastReportedDayId: AgentSpendDay["id"];
    }
);

export interface AgentSpendBudget {
  id: string;
  spaceId: string;
  name: string;
  /** Vendor-reported USD to date, total budget and planned spend by today. */
  used: number;
  limit: number;
  pace: number;
}

export type AgentSpendOrder = "latest-report" | "largest-figure";

export type AgentSpendProps = Omit<
  WidgetFrameProps,
  | "title"
  | "icon"
  | "children"
  | "footer"
  | "loadingPlaceholder"
  | "seeAll"
  | "menu"
> & {
  records: readonly AgentSpendRecord[];
  /** Up to 14 calendar days, oldest first, ending today. */
  days: readonly AgentSpendDay[];
  budgets?: readonly AgentSpendBudget[];
  /** Filter records and budgets by saved space IDs, independent of header decorations. */
  scopeIds?: readonly string[];
  order?: AgentSpendOrder;
  onOrderChange?: (order: AgentSpendOrder) => void;
  menu?: Omit<NonNullable<WidgetFrameProps["menu"]>, "order">;
  seeAll?:
    { href: string; onClick?: never } | { onClick: () => void; href?: never };
  onHowToStop?: () => void;
  onHowToStopAgent?: (agentId: string) => void;
};

const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});

const budgetMoney = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 0,
});

const intervalMoney = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  trailingZeroDisplay: "stripIfInteger",
});

const orderOptions = [
  { value: "latest-report", label: "Latest report" },
  { value: "largest-figure", label: "Largest figure" },
] as const;

const reportRank = { reported: 0, subscription: 1, stopped: 2 } as const;

export function compareReports(
  a: AgentSpendRecord | undefined,
  b: AgentSpendRecord | undefined,
  order: AgentSpendOrder,
) {
  if (a && b && "reportAgeMinutes" in a && "reportAgeMinutes" in b) {
    return order === "largest-figure"
      ? b.report.amount - a.report.amount
      : a.reportAgeMinutes - b.reportAgeMinutes;
  }
  return (
    reportRank[a?.report.kind ?? "stopped"] -
    reportRank[b?.report.kind ?? "stopped"]
  );
}

export function SpendIntervalCaption({
  agent,
  label,
}: {
  agent: SpendFigureAgent;
  label: string;
}) {
  const { vendor, harness, ...identity } = agent;
  return (
    <span className={styles.intervalCaption}>
      <AgentMark {...identity} harness={harness ?? vendor} nested />{" "}
      <span>{label}</span>
    </span>
  );
}

function SpendIntervalNotes({
  intervals,
  className,
}: {
  intervals: ReturnType<typeof spendHistory>["intervals"];
  className?: string;
}) {
  if (!intervals.length) return null;

  return (
    <div className={className}>
      {intervals.map(({ key, agent, label }) => (
        <p className={styles.intervalNote} key={key}>
          <SpendIntervalCaption agent={agent} label={label} />
        </p>
      ))}
    </div>
  );
}

export function SpendHistory({
  points,
  chartStops,
  intervals,
}: Omit<ReturnType<typeof spendHistory>, "todayTotal">) {
  const t = useTranslations();
  const first = points[0];
  const latest = points.at(-1);
  if (!first || !latest) return null;

  const name = `Agent spend, last ${String(points.length)} days`;
  const crossesWindow = intervals.some(
    ({ interval: { from, to } }) =>
      from.dayId < first.id || (to !== undefined && to.dayId > latest.id),
  );
  const average = crossesWindow
    ? undefined
    : (points.reduce((sum, { value }) => sum + value, 0) +
        intervals.reduce((sum, { interval }) => sum + interval.amount, 0)) /
      points.length;
  const reference = average !== undefined && average >= 0 ? average : undefined;
  const averageWords =
    average === undefined
      ? undefined
      : `Average reported spend ${money.format(average)} per day.`;
  const relation =
    reference === undefined || latest.unallocated
      ? undefined
      : latest.value > reference
        ? "Above"
        : latest.value < reference
          ? "Below"
          : "At";
  const stoppedNames = chartStops.map(({ agent }) => agent.name);
  const stoppedLabel = new Intl.ListFormat("en-US").format(stoppedNames);

  return (
    <Figure
      className={styles.figure}
      name={name}
      aria-description={
        latest.unallocated && reference !== undefined ? averageWords : undefined
      }
      takeaway={
        relation && reference !== undefined
          ? `${relation} the ${money.format(reference)} average, so far.`
          : reference === undefined
            ? averageWords
            : undefined
      }
      takeawayPosition="footnote"
      table={barSeriesTable(t, points, {
        caption: name,
        valueColumn: "Reported",
      })}
    >
      <BarSeries
        name="Agent spend per day"
        points={points}
        average={reference}
      />
      <SpendIntervalNotes intervals={intervals} />
      {stoppedLabel && (
        <p className={styles.legend}>
          <span aria-hidden="true" />
          Incomplete: {stoppedLabel} stopped reporting
        </p>
      )}
    </Figure>
  );
}

export function GoalBudgets({
  budgets,
}: {
  budgets: readonly AgentSpendBudget[];
}) {
  const name = "Goal budgets against today's pace";
  const furthestOverPace = budgets.reduce<AgentSpendBudget | undefined>(
    (largest, budget) =>
      budget.used - budget.pace > (largest ? largest.used - largest.pace : 0)
        ? budget
        : largest,
    undefined,
  );

  const table: FigureTableData = {
    caption: name,
    columns: [
      { id: "name", label: "Goal" },
      { id: "used", label: "Spent", numeric: true },
      { id: "limit", label: "Budget", numeric: true },
      { id: "pace", label: "Today's pace", numeric: true },
    ],
    rows: budgets.map(({ id, name, used, limit, pace }) => ({
      id,
      cells: {
        name,
        used: budgetMoney.format(used),
        limit: budgetMoney.format(limit),
        pace: budgetMoney.format(pace),
      },
    })),
  };

  return (
    <Figure
      className={styles.figure}
      name={name}
      takeaway={
        furthestOverPace ? (
          <>
            <bdi>{furthestOverPace.name}</bdi> is over pace by{" "}
            {budgetMoney.format(furthestOverPace.used - furthestOverPace.pace)}.
          </>
        ) : (
          "Every budget is within today's pace."
        )
      }
      table={table}
    >
      <div className={styles.budgets}>
        {budgets.map(({ id, name, used, limit, pace }) => {
          const overPace = used - pace;
          return (
            <div key={id}>
              <p className={styles.budgetName}>{name}</p>
              <MeterGauge
                name={`${name} budget`}
                max={limit}
                value={used}
                formatValue={(amount) => budgetMoney.format(amount)}
                ticks={[{ value: pace, label: "today" }]}
                context={
                  overPace > 0
                    ? `Over pace by ${budgetMoney.format(overPace)}`
                    : undefined
                }
                valueText={`${budgetMoney.format(used)} of ${budgetMoney.format(limit)}, ${overPace > 0 ? "over" : "within"} today's pace of ${budgetMoney.format(pace)}`}
              />
            </div>
          );
        })}
      </div>
    </Figure>
  );
}

function coversDay(
  { from, to }: AgentSpendInterval,
  dayId: AgentSpendDay["id"],
) {
  return from.dayId <= dayId && (!to || dayId <= to.dayId);
}

export function spendHistory(
  days: readonly AgentSpendDay[],
  records: readonly AgentSpendRecord[],
) {
  const todayTotal = records.reduce(
    (sum, record) =>
      sum +
      ("reportAgeMinutes" in record
        ? record.report.amountPeriod === "cumulative"
          ? (record.todayAmount ?? 0)
          : record.report.amount
        : 0),
    0,
  );
  const intervals = records.flatMap(({ id: recordId, agent, knownIntervals }) =>
    (knownIntervals ?? [])
      .filter(
        (interval) =>
          Number.isFinite(interval.amount) &&
          interval.amount !== 0 &&
          days.some(({ id }) => coversDay(interval, id)),
      )
      .map((interval) => ({
        interval,
        agent,
        key: `${String(recordId.length)}:${recordId}${interval.id}`,
        label: `${intervalMoney.format(interval.amount)} reported ${
          interval.to
            ? `${interval.from.label} to ${interval.to.label}`
            : `since ${interval.from.label}`
        }`,
      })),
  );
  const stopped = records.filter(({ report }) => report.kind === "stopped");
  const points = days.map(({ id, label }, index): BarSeriesPoint => {
    const today = index === days.length - 1;
    const unallocated = intervals.some(({ interval }) =>
      coversDay(interval, id),
    );
    return {
      id,
      label,
      unallocated,
      value: today
        ? todayTotal
        : records.reduce(
            (sum, { dailyAmounts }) => sum + (dailyAmounts?.[id] ?? 0),
            0,
          ),
      incomplete:
        today ||
        unallocated ||
        records.some(({ incompleteDayIds }) =>
          incompleteDayIds?.includes(id),
        ) ||
        stopped.some(
          (record) =>
            "lastReportedDayId" in record && record.lastReportedDayId < id,
        ),
    };
  });
  const chartStops = stopped.filter(
    (record) =>
      "lastReportedDayId" in record &&
      days.slice(0, -1).some(({ id }) => record.lastReportedDayId < id),
  );
  return { points, chartStops, intervals, todayTotal };
}

export function AgentSpend({
  records,
  days,
  budgets = [],
  scopeIds,
  order,
  onOrderChange,
  menu,
  size = "M",
  state,
  seeAll,
  onHowToStop,
  onHowToStopAgent,
  ...frameProps
}: AgentSpendProps) {
  const [selectedOrder, setSelectedOrder] =
    useState<AgentSpendOrder>("latest-report");
  const activeOrder = order ?? selectedOrder;
  const inScope = ({ spaceId }: { spaceId: string }) =>
    !scopeIds?.length || scopeIds.includes(spaceId);
  const visibleRecords = records.filter(inScope);
  const visibleBudgets = budgets.filter(inScope);
  const stopped = visibleRecords.filter(
    ({ report }) => report.kind === "stopped",
  );
  const subscriptions = visibleRecords.filter(
    ({ report }) => report.kind === "subscription",
  );
  const history = spendHistory(days, visibleRecords);
  const { points, intervals, todayTotal } = history;
  const subscriptionText = subscriptions.length
    ? `${String(subscriptions.length)} on a subscription`
    : "";
  const stoppedText = stopped.length
    ? `${String(stopped.length)} not reporting`
    : "";
  const comparison = [subscriptionText, stoppedText]
    .filter(Boolean)
    .join(" · ");
  const amount = money.format(todayTotal);
  const phone = size === "phone";
  const small = size === "S";
  const compact = phone || small;
  const frameState =
    state?.kind === "empty"
      ? { message: "Nothing reported yet", ...state }
      : !visibleRecords.length && (!state || state.kind === "ready")
        ? { kind: "empty" as const, message: "Nothing reported yet" }
        : state?.kind === "loading"
          ? { ...state, shape: state.shape ?? ("bars" as const) }
          : state;
  const wordBars = (
    <BarSeries
      className={styles.wordBars}
      name={`Agent spend per day, last ${String(days.length)} days`}
      points={points}
      size="word"
    />
  );
  const content = phone ? (
    <div className={styles.phone}>
      <p>
        {amount} today
        {stoppedText && (
          <span>
            <span className={styles.phoneSeparator} aria-hidden="true">
              ·
            </span>
            {stoppedText}
          </span>
        )}
      </p>
      {wordBars}
      <SpendIntervalNotes
        intervals={intervals}
        className={styles.compactNotes}
      />
    </div>
  ) : (
    <div className={styles.content}>
      <div className={small ? styles.compact : undefined}>
        <StatFigure
          className={styles.stat}
          name="Agent spend today"
          value={amount}
          label="today"
          comparison={compact ? undefined : comparison}
        />
        {small && wordBars}
        {small && comparison && (
          <p className={styles.comparison}>{comparison}</p>
        )}
        {small && (
          <SpendIntervalNotes
            intervals={intervals}
            className={styles.compactNotes}
          />
        )}
      </div>
      {!compact && (
        <div className={styles.detail}>
          <SpendHistory {...history} />
          <div className={styles.rows}>
            {visibleRecords
              .sort((a, b) => compareReports(a, b, activeOrder))
              .map((record) => (
                <SpendFigure
                  key={record.id}
                  agent={record.agent}
                  report={record.report}
                  agentHref={record.agentHref}
                  onHowToStop={
                    onHowToStopAgent &&
                    (() => {
                      onHowToStopAgent(record.id);
                    })
                  }
                />
              ))}
          </div>
        </div>
      )}
      {size === "L" && visibleBudgets.length > 0 && (
        <GoalBudgets budgets={visibleBudgets} />
      )}
    </div>
  );

  return (
    <WidgetFrame
      {...frameProps}
      title="Agent spend"
      icon={Coins}
      size={size}
      state={frameState}
      menu={{
        ...menu,
        order: {
          value: activeOrder,
          options: orderOptions,
          onChange(value) {
            const option = orderOptions.find(
              (option) => option.value === value,
            );
            if (!option) return;
            setSelectedOrder(option.value);
            onOrderChange?.(option.value);
          },
        },
      }}
      loadingPlaceholder={content}
      seeAll={seeAll && { ...seeAll, label: "See spend by goal" }}
      footer={
        !phone && (
          <p className={styles.footer}>
            Reported by agents
            {onHowToStop && (
              <>
                <span aria-hidden="true"> · </span>
                <Button
                  className={styles.help}
                  variant="ghost"
                  size="sm"
                  onClick={onHowToStop}
                >
                  How to stop an agent
                  <Icon className={styles.chevron} icon={ChevronRight} />
                </Button>
              </>
            )}
          </p>
        )
      }
    >
      {content}
    </WidgetFrame>
  );
}
