import type { ReactNode } from "react";
import { formats } from "../../format";
import type { Translate } from "../../../messages";
import type { DotStripAppearance } from "../dot-strip";
import type { FigureTableData } from "../figure";

export type TimelineChartHealth = "success" | "warning" | "danger" | "neutral";

export interface TimelineChartPeriod {
  id: string;
  /** Period name for descriptions, such as "Week 8". */
  label: string;
  appearance: DotStripAppearance;
}

export type TimelineChartWindow = "week" | "month" | "later" | "repeating";

interface TimelineChartItemBase {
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
    | {
        kind: "recurring";
        /** Short id drawn before the repeat icon, such as "G-5". */
        keyLabel?: string;
        /** Short cadence word, such as "weekly". */
        cadence: string;
        /** Oldest first. */
        periods: readonly TimelineChartPeriod[];
        /** Words for the periods, such as "held 7 of 8 periods". */
        summary?: string;
        /** ISO end of the current period, for the Agenda's date tile. */
        next?: string;
      }
  );

const millisecondsPerDay = 86400000;

export function calendarDay(date: string) {
  return Date.parse(date) / millisecondsPerDay;
}

export function isoDay(day: number) {
  return new Date(day * millisecondsPerDay).toISOString().slice(0, 10);
}

export function formatDay(day: number, locale: string) {
  return formats(locale, "UTC").monthDay(day * millisecondsPerDay);
}

export function formatDayTime(day: number, hhmm: string, locale: string) {
  const match = /^([01]?\d|2[0-3]):([0-5]\d)$/.exec(hhmm);
  if (!match) return `${formatDay(day, locale)} ${hhmm}`;
  const timestamp =
    day * millisecondsPerDay +
    (Number(match[1]) * 60 + Number(match[2])) * 60_000;
  return formats(locale, "UTC").dateTime(timestamp, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

export function agendaDate(day: number, today: number, locale: string) {
  const timestamp = day * millisecondsPerDay;
  const elapsed = day - today;
  return {
    top: formats(locale, "UTC").dateTime(
      timestamp,
      elapsed >= 0 && elapsed < 7 ? { weekday: "short" } : { month: "short" },
    ),
    bottom: new Date(timestamp).getUTCDate(),
  };
}

export interface TimelineChartLabels {
  /** Words for a due day, given whole days from today; negative is past. */
  relative: (days: number) => string;
  today: string;
  ongoing: string;
  windows: Record<TimelineChartWindow, string>;
  noOwner: string;
  everyWeek: string;
  periodEnds: string;
  /** A weekly item's next due day in the agenda; `days` as in `relative`. */
  thenWeekly: (days: number) => string;
  nextPeriodEnds: (date: string) => string;
  lastPeriodEnded: (date: string) => string;
  ends: (dates: string) => string;
  by: (date: string, time: string) => string;
  todayBy: (time: string) => string;
  empty: (name: string) => string;
  /** How a recurring item's period turned out, by its dot. */
  outcomes: Record<DotStripAppearance, (period: string) => string>;
  caption: string;
  columns: { label: string; due: string; state: string; owner: string };
}

export function timelineChartLabels(t: Translate): TimelineChartLabels {
  return {
    relative: (days) => {
      if (days === 0) return t("ui.patterns.timelineChart.dueToday");
      if (days === 1) return t("ui.patterns.timelineChart.dueTomorrow");
      return days < 0
        ? t("ui.patterns.timelineChart.pastDeadline", { days: String(-days) })
        : t("ui.patterns.timelineChart.dueIn", { days: String(days) });
    },
    today: t("ui.patterns.timelineChart.today"),
    ongoing: t("ui.patterns.timelineChart.ongoing"),
    windows: {
      week: t("ui.patterns.timelineChart.thisWeek"),
      month: t("ui.patterns.timelineChart.thisMonth"),
      later: t("ui.patterns.timelineChart.later"),
      repeating: t("ui.patterns.timelineChart.repeating"),
    },
    noOwner: t("ui.patterns.timelineChart.noOwner"),
    everyWeek: t("ui.patterns.timelineChart.everyWeek"),
    periodEnds: t("ui.patterns.timelineChart.periodEnds"),
    thenWeekly: (days) =>
      t("ui.patterns.timelineChart.thenWeekly", {
        due:
          days === 0
            ? "today"
            : days === 1
              ? "tomorrow"
              : days < 0
                ? "past"
                : "ahead",
        days: String(Math.abs(days)),
      }),
    nextPeriodEnds: (date) =>
      t("ui.patterns.timelineChart.nextPeriodEnds", { date }),
    lastPeriodEnded: (date) =>
      t("ui.patterns.timelineChart.lastPeriodEnded", { date }),
    ends: (dates) => t("ui.patterns.timelineChart.ends", { dates }),
    by: (date, time) => t("ui.patterns.timelineChart.by", { date, time }),
    todayBy: (time) => t("ui.patterns.timelineChart.todayBy", { time }),
    empty: (name) => t("ui.patterns.timelineChart.empty", { name }),
    outcomes: {
      check: (period) => t("ui.patterns.timelineChart.held", { period }),
      cross: (period) => t("ui.patterns.timelineChart.failed", { period }),
      open: (period) => t("ui.patterns.timelineChart.open", { period }),
      missing: (period) =>
        t("ui.patterns.timelineChart.updateMissing", { period }),
      positive: (period) => t("ui.patterns.timelineChart.onTrack", { period }),
      caution: (period) => t("ui.patterns.timelineChart.atRisk", { period }),
      negative: (period) => t("ui.patterns.timelineChart.offTrack", { period }),
      empty: (period) => t("ui.patterns.timelineChart.notSet", { period }),
    },
    caption: t("ui.patterns.timelineChart.caption"),
    columns: {
      label: t("ui.patterns.timelineChart.deadlineColumn"),
      due: t("ui.patterns.timelineChart.dueColumn"),
      state: t("ui.patterns.timelineChart.stateColumn"),
      owner: t("ui.patterns.timelineChart.ownerColumn"),
    },
  };
}

export function relativeDue(
  t: Translate,
  day: number,
  today: number,
  labels: Pick<TimelineChartLabels, "relative"> = timelineChartLabels(t),
) {
  return labels.relative(day - today);
}

export function resolveItem(
  item: TimelineChartItem,
  today: number,
  labels: TimelineChartLabels,
  locale: string,
) {
  const ends =
    item.kind === "weekly"
      ? [...new Set(item.ends.map(calendarDay))].sort((a, b) => a - b)
      : [];
  const due =
    item.kind === "weekly"
      ? (ends.find((day) => day >= today) ?? ends.at(-1) ?? today)
      : item.kind === "recurring"
        ? item.next
          ? calendarDay(item.next)
          : today
        : calendarDay(item.due);
  const date =
    item.kind === "point"
      ? formatDayTime(due, item.time, locale)
      : item.kind === "recurring" && !item.next
        ? ""
        : formatDay(due, locale);
  const relative = labels.relative(due - today);
  const periodDescriptions =
    item.kind === "recurring"
      ? formats(locale).list(
          item.periods.map(({ label, appearance }) =>
            labels.outcomes[appearance](label),
          ),
          "comma",
        )
      : "";
  return {
    item,
    due,
    date,
    relative,
    ends,
    periodDescriptions,
    overdue: item.kind === "span" && due < today,
    owner: item.owner?.label ?? labels.noOwner,
  };
}

export type ResolvedItem = ReturnType<typeof resolveItem>;

export function itemName(item: TimelineChartItem) {
  return item.kind === "recurring"
    ? [item.keyLabel, item.label].filter(Boolean).join(" ")
    : item.label;
}

export function agendaWindow(
  { item, due }: ResolvedItem,
  today: number,
): TimelineChartWindow {
  if (item.kind === "recurring" || item.kind === "weekly") return "repeating";
  const date = new Date(today * millisecondsPerDay);
  const weekEnd = today + ((7 - date.getUTCDay()) % 7);
  if (due <= weekEnd) return "week";
  const monthEnd =
    date.setUTCMonth(date.getUTCMonth() + 1, 0) / millisecondsPerDay;
  return due <= monthEnd ? "month" : "later";
}

export function timelineChartTable(
  t: Translate,
  items: readonly TimelineChartItem[],
  {
    today,
    caption,
    labels,
    locale,
  }: {
    today: string;
    locale: string;
    caption?: string;
    labels?: Partial<TimelineChartLabels>;
  },
): FigureTableData {
  const text = { ...timelineChartLabels(t), ...labels };
  return {
    caption: caption ?? text.caption,
    columns: [
      { id: "label", label: text.columns.label },
      { id: "due", label: text.columns.due },
      { id: "state", label: text.columns.state },
      { id: "owner", label: text.columns.owner },
    ],
    rows: items.map((item) => {
      const entry = resolveItem(item, calendarDay(today), text, locale);
      const weekly = item.kind === "weekly";
      const name = itemName(item);
      return {
        id: item.id,
        cells: {
          label: weekly ? `${name} · ${text.periodEnds}` : name,
          due: weekly
            ? formats(locale).list(
                entry.ends.map((day) => formatDay(day, locale)),
                "comma",
              )
            : item.kind === "recurring"
              ? [item.cadence, item.summary, entry.periodDescriptions]
                  .filter(Boolean)
                  .join(" · ")
              : `${entry.date} · ${entry.relative}`,
          state: item.state?.label ?? "",
          owner: entry.owner,
        },
      };
    }),
  };
}
