import { formats } from "../../../format";
import { calendarDay } from "../../../patterns/timeline-chart";
import type { WidgetFrameState } from "../../../patterns/widget-frame";

const dayMs = 86_400_000;

function isoDay(day: number) {
  return new Date(day * dayMs).toISOString().slice(0, 10);
}

export function formatDoneLatelyDay(day: number, locale: string) {
  return formats(locale, "UTC").monthDay(day * dayMs);
}

export type DoneLatelyWeek = {
  spaceId: string;
  /** ISO calendar date of the Monday that starts this bucket. */
  weekOf: string;
  goalsAchieved?: number;
  resultsAccepted: number;
};

export type DoneLatelyVisibilityInput = {
  /** The current ISO calendar date in the reader's time zone. */
  today: string;
  /** Full totals from visible spaces. The latest bucket is counted through today. */
  weeks: readonly DoneLatelyWeek[];
  /** Saved Space IDs, independent of any labels and controls in the frame. */
  scopeIds?: readonly string[];
  state?: WidgetFrameState;
};

export function doneLatelyWeek(today: string) {
  const end = calendarDay(today);
  const weekday = new Date(today).getUTCDay();
  return { start: end - ((weekday + 6) % 7), end };
}

export function doneLatelyScope(scopeIds?: readonly string[]) {
  // An empty list is a filter that matches no space; only an absent one matches all.
  const ids = scopeIds && new Set(scopeIds);
  return (spaceId: string) => !ids || ids.has(spaceId);
}

function totals(
  weeks: readonly DoneLatelyWeek[],
  monday: string,
  inScope: (spaceId: string) => boolean,
) {
  let goalsAchieved = 0;
  let hasGoals = false;
  let resultsAccepted = 0;
  for (const week of weeks) {
    if (week.weekOf !== monday || !inScope(week.spaceId)) continue;
    if (week.goalsAchieved !== undefined) {
      hasGoals = true;
      goalsAchieved += week.goalsAchieved;
    }
    resultsAccepted += week.resultsAccepted;
  }
  return {
    goalsAchieved: hasGoals ? goalsAchieved : undefined,
    resultsAccepted,
  };
}

export function doneLatelyTotals(input: DoneLatelyVisibilityInput) {
  const { start } = doneLatelyWeek(input.today);
  return totals(input.weeks, isoDay(start), doneLatelyScope(input.scopeIds));
}

export function isDoneLatelyHidden(input: DoneLatelyVisibilityInput) {
  const state = input.state?.kind ?? "ready";
  if (state !== "ready") return state === "empty";
  const { goalsAchieved, resultsAccepted } = doneLatelyTotals(input);
  return (goalsAchieved ?? 0) === 0 && resultsAccepted === 0;
}

export function doneLatelySeries(
  input: DoneLatelyVisibilityInput,
  locale: string,
  labelFor: (date: string) => string,
) {
  const { start } = doneLatelyWeek(input.today);
  const inScope = doneLatelyScope(input.scopeIds);
  return Array.from({ length: 8 }, (_, index) => {
    const day = start - (7 - index) * 7;
    const id = isoDay(day);
    const tick = formatDoneLatelyDay(day, locale);
    return {
      id,
      tick,
      label: labelFor(tick),
      value: totals(input.weeks, id, inScope).resultsAccepted,
    };
  });
}
