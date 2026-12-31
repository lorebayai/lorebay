"use client";

import { useTranslations } from "#translator";
import { ChevronRight, Coins } from "lucide-react";
import { useState, type MouseEvent } from "react";
import type { Translate } from "../../../../messages";
import { useFormats, type Formats } from "../../../format";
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
  formatSpendAmount,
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
  /** Vendor-reported amount in the record's unit that cannot be allocated to a single day. */
  amount: number;
  /** Endpoints already resolved to the reader's time zone, such as Mon 4:00 PM. */
  from: { dayId: AgentSpendDay["id"]; label: string };
  /** Last touched local day and actual end label, which can name the next day at 12:00 AM. Omit for "since" through today. */
  to?: { dayId: AgentSpendDay["id"]; label: string };
}

type ReportedSpend = Extract<SpendReport, { kind: "reported" }>;

export type AgentSpendRecord = {
  id: string;
  /** Stable agent ID when one agent has series in more than one unit. */
  agentId?: string;
  /** Unit label on every series, including stopped ones; omitted or USD means US dollars. */
  unit?: string;
  /** Exact ISO timestamp of the latest report for ordering and tie-breaking. */
  asOf?: string;
  spaceId: string;
  agent: SpendFigureAgent;
  agentHref?: string;
  /** Vendor-reported amounts in the record's unit by day ID, excluding today's report. */
  dailyAmounts?: Readonly<Record<string, number>>;
  /** Historical day IDs whose reported amounts cover only part of the day. */
  incompleteDayIds?: readonly AgentSpendDay["id"][];
  /** Known intervals in the record's unit overlapping the supplied reader-local day window. */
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
          /** Amount in the record's unit allocated to today, including a known zero. */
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
  /** Show "Last reported {date}" on stopped rows instead of "Reports stopped {age} ago". */
  showLastReported?: boolean;
  /** Render the complete breakdown on both desktop and phone (used in the opened panel). */
  full?: boolean;
  onNavigateAgent?: (
    href: string,
    event: MouseEvent<HTMLAnchorElement>,
  ) => void;
  onHowToStop?: () => void;
  onHowToStopAgent?: (agentId: string) => void;
};

const orderValues = ["latest-report", "largest-figure"] as const;

const reportRank = { reported: 0, subscription: 1, stopped: 2 } as const;

const isolate = (text: string) => `\u2068${text}\u2069`;
const wholeMoney = (format: Formats, amount: number) =>
  format.money(amount, { maximumFractionDigits: 0 });
const unitKey = (unit?: string) => (unit ? unit.toLowerCase() : "usd");
const agentKey = (record: AgentSpendRecord) => record.agentId ?? record.id;
const roundAmount = (value: number) =>
  Number.isFinite(value) ? Number(value.toFixed(6)) || 0 : value;
const recordTimestamp = (record: AgentSpendRecord) =>
  record.asOf ? Date.parse(record.asOf) : Number.NaN;
const recordToday = (record: AgentSpendRecord) =>
  "reportAgeMinutes" in record
    ? record.report.amountPeriod === "cumulative"
      ? (record.todayAmount ?? 0)
      : record.report.amount
    : 0;
const formatUnit = (
  t: Translate,
  format: Formats,
  amount: number,
  unit?: string,
  options?: Parameters<Formats["money"]>[1],
) => formatSpendAmount(t, format, amount, unit, options);

function compareByRecency(a: AgentSpendRecord, b: AgentSpendRecord) {
  const at = recordTimestamp(a);
  const bt = recordTimestamp(b);
  if (Number.isFinite(at) && Number.isFinite(bt) && at !== bt) return bt - at;
  if ("reportAgeMinutes" in a && "reportAgeMinutes" in b) {
    return a.reportAgeMinutes - b.reportAgeMinutes;
  }
  if ("lastReportedDayId" in a && "lastReportedDayId" in b) {
    return b.lastReportedDayId < a.lastReportedDayId
      ? -1
      : b.lastReportedDayId > a.lastReportedDayId
        ? 1
        : 0;
  }
  return 0;
}

export function compareReports(
  a: AgentSpendRecord | undefined,
  b: AgentSpendRecord | undefined,
  order: AgentSpendOrder,
) {
  const rank =
    reportRank[a?.report.kind ?? "stopped"] -
    reportRank[b?.report.kind ?? "stopped"];
  if (rank !== 0 || !a || !b) return rank;
  if (
    order === "largest-figure" &&
    "reportAgeMinutes" in a &&
    "reportAgeMinutes" in b
  ) {
    const au = unitKey(a.unit);
    const bu = unitKey(b.unit);
    if (au !== bu) {
      if (au === "usd") return -1;
      if (bu === "usd") return 1;
      return au < bu ? -1 : au > bu ? 1 : 0;
    }
    return b.report.amount - a.report.amount;
  }
  return compareByRecency(a, b);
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
  unit,
}: Omit<ReturnType<typeof spendHistory>, "todayTotal"> & {
  unit?: string;
}) {
  const t = useTranslations();
  const format = useFormats();
  const first = points[0];
  const latest = points.at(-1);
  if (!first || !latest) return null;

  const fmt = (value: number) => formatUnit(t, format, value, unit);
  const fmtAvg = (value: number) =>
    formatUnit(
      t,
      format,
      Math.abs(value) >= 0.01 ? Math.round(value * 100) / 100 : value,
      unit,
    );
  const name = t("ui.agentWidgets.agentSpend.historyName", {
    count: points.length,
  });
  const crossesWindow = intervals.some(
    ({ interval: { from, to } }) =>
      from.dayId < first.id || (to !== undefined && to.dayId > latest.id),
  );
  const windowSum = roundAmount(
    points.reduce((sum, { value }) => sum + value, 0) +
      intervals.reduce((sum, { interval }) => sum + interval.amount, 0),
  );
  const average = crossesWindow ? undefined : windowSum / points.length;
  const reference = average !== undefined && average >= 0 ? average : undefined;
  const averageWords =
    average === undefined
      ? undefined
      : t("ui.agentWidgets.agentSpend.averagePerDay", {
          amount: fmtAvg(average),
        });
  const latestTotal = roundAmount(latest.value * points.length);
  const takeaway =
    reference === undefined
      ? averageWords
      : latest.unallocated
        ? undefined
        : t(
            latestTotal > windowSum
              ? "ui.agentWidgets.agentSpend.aboveAverage"
              : latestTotal < windowSum
                ? "ui.agentWidgets.agentSpend.belowAverage"
                : "ui.agentWidgets.agentSpend.atAverage",
            { amount: fmtAvg(reference) },
          );
  const stoppedList = chartStops.length
    ? format.list(
        chartStops.map(({ id, agent }) => <bdi key={id}>{agent.name}</bdi>),
        "and",
      )
    : undefined;

  return (
    <Figure
      className={styles.figure}
      name={name}
      aria-description={
        latest.unallocated && reference !== undefined ? averageWords : undefined
      }
      takeaway={takeaway}
      takeawayPosition="footnote"
      table={barSeriesTable(t, points, {
        caption: name,
        unit: fmt,
        valueColumn: t("ui.agentWidgets.agentSpend.reportedColumn"),
      })}
    >
      <BarSeries
        name={t("ui.agentWidgets.agentSpend.historyChartName")}
        points={points}
        unit={fmt}
        average={reference}
      />
      <SpendIntervalNotes intervals={intervals} />
      {stoppedList && (
        <p className={styles.legend}>
          <span aria-hidden="true" />
          <span>
            {t.rich("ui.agentWidgets.agentSpend.incompleteStopped", {
              names: () => stoppedList,
            })}
          </span>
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
  const t = useTranslations();
  const format = useFormats();
  const name = t("ui.agentWidgets.agentSpend.budgetsName");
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
      { id: "name", label: t("ui.agentWidgets.agentSpend.goalColumn") },
      {
        id: "used",
        label: t("ui.agentWidgets.agentSpend.spentColumn"),
        numeric: true,
      },
      {
        id: "limit",
        label: t("ui.agentWidgets.agentSpend.budgetColumn"),
        numeric: true,
      },
      {
        id: "pace",
        label: t("ui.agentWidgets.agentSpend.paceColumn"),
        numeric: true,
      },
    ],
    rows: budgets.map(({ id, name, used, limit, pace }) => ({
      id,
      cells: {
        name,
        used: wholeMoney(format, used),
        limit: wholeMoney(format, limit),
        pace: wholeMoney(format, pace),
      },
    })),
  };

  return (
    <Figure
      className={styles.figure}
      name={name}
      takeaway={
        furthestOverPace
          ? t.rich("ui.agentWidgets.agentSpend.overPaceTakeaway", {
              name: furthestOverPace.name,
              amount: wholeMoney(
                format,
                furthestOverPace.used - furthestOverPace.pace,
              ),
              v: (chunks) => <bdi>{chunks}</bdi>,
            })
          : t("ui.agentWidgets.agentSpend.withinPaceTakeaway")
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
                name={t("ui.agentWidgets.agentSpend.budgetMeterName", {
                  name: isolate(name),
                })}
                max={limit}
                value={used}
                formatValue={(amount) => wholeMoney(format, amount)}
                ticks={[
                  {
                    value: pace,
                    label: t("ui.agentWidgets.agentSpend.todayTick"),
                  },
                ]}
                context={
                  overPace > 0
                    ? t("ui.agentWidgets.agentSpend.overPaceBy", {
                        amount: wholeMoney(format, overPace),
                      })
                    : undefined
                }
                valueText={t(
                  overPace > 0
                    ? "ui.agentWidgets.agentSpend.budgetValueOver"
                    : "ui.agentWidgets.agentSpend.budgetValueWithin",
                  {
                    used: wholeMoney(format, used),
                    limit: wholeMoney(format, limit),
                    pace: wholeMoney(format, pace),
                  },
                )}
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
  t: Translate,
  format: Formats,
  stoppedAgentIds?: ReadonlySet<string>,
) {
  const todayTotal = roundAmount(
    records.reduce((sum, record) => sum + recordToday(record), 0),
  );
  const intervals = records.flatMap(
    ({ id: recordId, unit, agent, knownIntervals }) =>
      (knownIntervals ?? [])
        .filter(
          (interval) =>
            Number.isFinite(interval.amount) &&
            interval.amount !== 0 &&
            days.some(({ id }) => coversDay(interval, id)),
        )
        .map((interval, index) => {
          const amount = formatUnit(
            t,
            format,
            interval.amount,
            unit,
            unitKey(unit) === "usd"
              ? { trailingZeroDisplay: "stripIfInteger" }
              : undefined,
          );
          return {
            interval,
            agent,
            key: `${String(recordId.length)}:${recordId}:${interval.id}:${String(index)}`,
            label: interval.to
              ? t("ui.agentWidgets.agentSpend.intervalRange", {
                  amount,
                  from: interval.from.label,
                  to: interval.to.label,
                })
              : t("ui.agentWidgets.agentSpend.intervalSince", {
                  amount,
                  from: interval.from.label,
                }),
          };
        }),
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
        : roundAmount(
            records.reduce(
              (sum, { dailyAmounts }) => sum + (dailyAmounts?.[id] ?? 0),
              0,
            ),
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
  const seenStopped = new Set<string>();
  const chartStops = stopped.filter((record) => {
    const key = agentKey(record);
    if (stoppedAgentIds && !stoppedAgentIds.has(key)) return false;
    if (seenStopped.has(key)) return false;
    const beforeEnd =
      "lastReportedDayId" in record &&
      days.slice(0, -1).some(({ id }) => record.lastReportedDayId < id);
    if (beforeEnd) seenStopped.add(key);
    return beforeEnd;
  });
  return { points, chartStops, intervals, todayTotal };
}

function groupByUnit(records: readonly AgentSpendRecord[]) {
  const groups = new Map<
    string,
    { key: string; unit?: string; today: number; records: AgentSpendRecord[] }
  >();
  for (const record of records) {
    if (record.report.kind !== "reported" && record.report.kind !== "stopped")
      continue;
    const key = unitKey(record.unit);
    const group = groups.get(key) ?? {
      key,
      unit: record.unit,
      today: 0,
      records: [],
    };
    group.today += recordToday(record);
    group.records.push(record);
    groups.set(key, group);
  }
  for (const group of groups.values()) {
    group.today = roundAmount(group.today);
  }
  const all = [...groups.values()];
  const headline =
    groups.get("usd") ??
    all.reduce<(typeof all)[number] | undefined>((best, group) => {
      if (!best) return group;
      if (group.today !== best.today)
        return group.today > best.today ? group : best;
      return group.key < best.key ? group : best;
    }, undefined);
  const others = all
    .filter((group) => group !== headline)
    .sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
  return { headline, others };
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
  showLastReported = false,
  full = false,
  onNavigateAgent,
  onHowToStop,
  onHowToStopAgent,
  ...frameProps
}: AgentSpendProps) {
  const t = useTranslations();
  const format = useFormats();
  const [selectedOrder, setSelectedOrder] =
    useState<AgentSpendOrder>("latest-report");
  const activeOrder = order ?? selectedOrder;
  const orderOptions = [
    {
      value: orderValues[0],
      label: t("ui.agentWidgets.agentSpend.orderLatestReport"),
    },
    {
      value: orderValues[1],
      label: t("ui.agentWidgets.agentSpend.orderLargestFigure"),
    },
  ] as const;
  const inScope = ({ spaceId }: { spaceId: string }) =>
    !scopeIds?.length || scopeIds.includes(spaceId);
  const visibleRecords = records.filter(inScope);
  const visibleBudgets = budgets.filter(inScope);
  const liveAgentIds = new Set(
    visibleRecords
      .filter(({ report }) => report.kind !== "stopped")
      .map(agentKey),
  );
  const stoppedAgentIds = new Set(
    visibleRecords.map(agentKey).filter((id) => !liveAgentIds.has(id)),
  );
  const usageIncludedIds = new Set(
    visibleRecords
      .filter(
        ({ report }) => report.kind !== "reported" && report.kind !== "stopped",
      )
      .map(agentKey),
  );
  const { headline, others } = groupByUnit(visibleRecords);
  const headlineUnit = headline?.unit;
  const fmtHeadline = (value: number) =>
    formatUnit(t, format, value, headlineUnit);
  const history = spendHistory(
    days,
    headline?.records ?? [],
    t,
    format,
    stoppedAgentIds,
  );
  const { points, intervals, todayTotal } = history;
  const newestStopped = new Map<string, AgentSpendRecord>();
  for (const record of visibleRecords) {
    const key = agentKey(record);
    if (!stoppedAgentIds.has(key)) continue;
    const current = newestStopped.get(key);
    if (!current || compareByRecency(record, current) < 0) {
      newestStopped.set(key, record);
    }
  }
  const rows = visibleRecords
    .filter((record) => {
      const key = agentKey(record);
      return !stoppedAgentIds.has(key) || newestStopped.get(key) === record;
    })
    .sort((a, b) => compareReports(a, b, activeOrder));
  const usageIncludedText = usageIncludedIds.size
    ? t("ui.agentWidgets.agentSpend.onSubscription", {
        count: usageIncludedIds.size,
      })
    : "";
  const stoppedText = stoppedAgentIds.size
    ? t("ui.agentWidgets.agentSpend.notReporting", {
        count: stoppedAgentIds.size,
      })
    : "";
  const comparison =
    usageIncludedText && stoppedText
      ? t("ui.agentWidgets.agentSpend.summaryBothWide", {
          subscriptions: usageIncludedText,
          stopped: stoppedText,
        })
      : usageIncludedText || stoppedText;
  const amount = fmtHeadline(todayTotal);
  const phone = size === "phone";
  const small = size === "S";
  const compact = phone || small;
  const emptyMessage = t("ui.agentWidgets.agentSpend.empty");
  const frameState =
    state?.kind === "empty"
      ? { message: emptyMessage, ...state }
      : !visibleRecords.length && (!state || state.kind === "ready")
        ? { kind: "empty" as const, message: emptyMessage }
        : state?.kind === "loading"
          ? { ...state, shape: state.shape ?? ("bars" as const) }
          : state;
  const wordBars = (
    <BarSeries
      className={styles.wordBars}
      name={t("ui.agentWidgets.agentSpend.historyChartDaysName", {
        count: days.length,
      })}
      unit={fmtHeadline}
      points={points}
      size="word"
    />
  );
  const visibleRows = full ? rows : rows.slice(0, 3);
  const spendRows = (
    <div className={styles.rows}>
      {visibleRows.map((record) => {
        const quietUnit =
          record.report.kind === "stopped" &&
          liveAgentIds.has(agentKey(record));
        const report =
          record.report.kind === "stopped" && quietUnit
            ? { ...record.report, unit: record.unit ?? "USD" }
            : record.report;
        const href = record.agentHref;
        return (
          <SpendFigure
            key={record.id}
            agent={record.agent}
            report={report}
            showLastReported={showLastReported || quietUnit}
            agentHref={href}
            onAgentClick={
              href && onNavigateAgent
                ? (event) => {
                    onNavigateAgent(href, event);
                  }
                : undefined
            }
            onHowToStop={
              onHowToStopAgent &&
              (() => {
                onHowToStopAgent(record.id);
              })
            }
          />
        );
      })}
    </div>
  );
  const content = phone ? (
    <div className={styles.phone}>
      <p>
        {t("ui.agentWidgets.agentSpend.amountToday", { amount })}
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
      {full && visibleRows.length > 0 && spendRows}
    </div>
  ) : (
    <div className={styles.content}>
      <div className={small ? styles.compact : undefined}>
        <StatFigure
          className={styles.stat}
          name={t("ui.agentWidgets.agentSpend.statName")}
          value={amount}
          label={t("ui.agentWidgets.agentSpend.todayLabel")}
          comparison={compact ? undefined : comparison}
        />
        {!compact && others.length > 0 && (
          <div className={styles.otherUnits}>
            {others.map((group) => (
              <span key={group.key}>
                {t("ui.agentWidgets.agentSpend.amountToday", {
                  amount: formatUnit(t, format, group.today, group.unit),
                })}
              </span>
            ))}
          </div>
        )}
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
          <SpendHistory {...history} unit={headlineUnit} />
          {spendRows}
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
      title={t("ui.agentWidgets.agentSpend.title")}
      icon={Coins}
      size={size}
      state={frameState}
      menu={
        compact || !rows.length || (state && state.kind !== "ready")
          ? menu
          : {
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
            }
      }
      loadingPlaceholder={content}
      seeAll={
        !full && seeAll
          ? { ...seeAll, label: t("ui.agentWidgets.agentSpend.seeAll") }
          : undefined
      }
      footer={
        !phone && (
          <p className={styles.footer}>
            {t("ui.agentWidgets.agentSpend.reportedByAgents")}
            {onHowToStop && (
              <>
                <span aria-hidden="true"> · </span>
                <Button
                  className={styles.help}
                  variant="ghost"
                  size="sm"
                  onClick={onHowToStop}
                >
                  {t("ui.agentWidgets.agentSpend.howToStop")}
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
