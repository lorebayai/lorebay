import type { ReactNode } from "react";
import type { FigureTableData } from "../figure";

export type TimelineChartHealth = "success" | "warning" | "danger" | "neutral";

export interface TimelineChartItemBase {
  id: string;
  label: string;
  context?: string;
  /** State content is a display-only label or chip. */
  state?: { label: string; content: ReactNode; health?: TimelineChartHealth };
  owner?: {
    label: string;
    agendaLabel?: string;
    /** The decorative endpoint mark has no focus stop of its own. */
    mark?: ReactNode;
    shape?: "round" | "square";
  };
}

/** Dates are ISO YYYY-MM-DD calendar days. Point times use local HH:mm. */
export type TimelineChartItem = TimelineChartItemBase &
  (
    | { kind: "span"; start?: string; due: string }
    | { kind: "point"; due: string; time: string }
    | { kind: "weekly"; ends: readonly [string, ...string[]] }
  );

const millisecondsPerDay = 86400000;
const monthAndDay = new Intl.DateTimeFormat("en-US", {
  month: "short",
  day: "numeric",
  timeZone: "UTC",
});
const month = new Intl.DateTimeFormat("en-US", {
  month: "short",
  timeZone: "UTC",
});
const weekday = new Intl.DateTimeFormat("en-US", {
  weekday: "short",
  timeZone: "UTC",
});

export function calendarDay(date: string) {
  return Date.parse(date) / millisecondsPerDay;
}

export function isoDay(day: number) {
  return new Date(day * millisecondsPerDay).toISOString().slice(0, 10);
}

export function formatDay(day: number) {
  return monthAndDay.format(day * millisecondsPerDay);
}

export function agendaDate(day: number, today: number) {
  const timestamp = day * millisecondsPerDay;
  const elapsed = day - today;
  return {
    top: (elapsed >= 0 && elapsed < 7 ? weekday : month).format(timestamp),
    bottom: new Date(timestamp).getUTCDate(),
  };
}

export interface TimelineChartLabels {
  /** Words for a due day, given whole days from today; negative is past. */
  relative: (days: number) => string;
  today: string;
  noOwner: string;
  everyWeek: string;
  periodEnds: string;
  thenWeekly: string;
  nextPeriodEnds: string;
  lastPeriodEnded: string;
  ends: (dates: string) => string;
  by: (when: string, time: string) => string;
  empty: (name: string) => string;
  caption: string;
  columns: { label: string; due: string; state: string; owner: string };
}

export const timelineChartLabels: TimelineChartLabels = {
  relative: (days) =>
    days === 0
      ? "today"
      : days === 1
        ? "tomorrow"
        : days < 0
          ? `${String(-days)} d past deadline`
          : `in ${String(days)} d`,
  today: "Today",
  noOwner: "No owner",
  everyWeek: "Every week",
  periodEnds: "period ends",
  thenWeekly: "then weekly",
  nextPeriodEnds: "Next period ends",
  lastPeriodEnded: "Last period ended",
  ends: (dates) => `ends ${dates}`,
  by: (when, time) => `${when} by ${time}`,
  empty: (name) => `${name}: nothing yet`,
  caption: "Deadlines",
  columns: { label: "Deadline", due: "Due", state: "State", owner: "Owner" },
};

export function relativeDue(
  day: number,
  today: number,
  labels: Pick<TimelineChartLabels, "relative"> = timelineChartLabels,
) {
  return labels.relative(day - today);
}

export function resolveItem(
  item: TimelineChartItem,
  today: number,
  labels: TimelineChartLabels = timelineChartLabels,
) {
  const ends =
    item.kind === "weekly"
      ? [...new Set(item.ends.map(calendarDay))].sort((a, b) => a - b)
      : [];
  const due =
    item.kind === "weekly"
      ? (ends.find((day) => day >= today) ?? ends.at(-1) ?? today)
      : calendarDay(item.due);
  const date =
    item.kind === "point" ? `${formatDay(due)} ${item.time}` : formatDay(due);
  const relative = relativeDue(due, today, labels);
  return {
    item,
    due,
    date,
    relative,
    ends,
    overdue: item.kind === "span" && due < today,
    owner: item.owner?.label ?? labels.noOwner,
  };
}

export type ResolvedItem = ReturnType<typeof resolveItem>;

export function timelineChartTable(
  items: readonly TimelineChartItem[],
  {
    today,
    caption,
    labels,
  }: {
    today: string;
    caption?: string;
    labels?: Partial<TimelineChartLabels>;
  },
): FigureTableData {
  const text = { ...timelineChartLabels, ...labels };
  return {
    caption: caption ?? text.caption,
    columns: [
      { id: "label", label: text.columns.label },
      { id: "due", label: text.columns.due },
      { id: "state", label: text.columns.state },
      { id: "owner", label: text.columns.owner },
    ],
    rows: items.map((item) => {
      const entry = resolveItem(item, calendarDay(today), text);
      const weekly = item.kind === "weekly";
      return {
        id: item.id,
        cells: {
          label: weekly ? `${item.label} · ${text.periodEnds}` : item.label,
          due: weekly
            ? entry.ends.map(formatDay).join(", ")
            : `${entry.date} · ${entry.relative}`,
          state: item.state?.label ?? "",
          owner: entry.owner,
        },
      };
    }),
  };
}
