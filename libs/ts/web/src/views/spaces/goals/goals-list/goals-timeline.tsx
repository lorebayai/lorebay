import { useLocale, useTranslations } from "#translator";
import { Figure } from "@lorebay/ui/figure";
import {
  calendarDay,
  TimelineChart,
  TimelineChartDraft,
  timelineChartTable,
  type TimelineChartHealth,
  type TimelineChartItem,
} from "@lorebay/ui/timeline-chart";
import { goalDate } from "../goal-page/goal-model";
import { healthTone } from "./goal-list-record";
import type { GoalListGoal } from "./goals-list-model";
import css from "./goals-list-view.module.css";

const timelineHealth = {
  good: "success",
  risk: "warning",
  attention: "warning",
  off: "danger",
  quiet: "neutral",
} satisfies Record<ReturnType<typeof healthTone>, TimelineChartHealth>;

const periodAppearance = {
  held: "check",
  failed: "cross",
  missing: "missing",
  open: "open",
} as const;

const cadences = new Map([
  ["day", "daily"],
  ["week", "weekly"],
  ["two weeks", "every two weeks"],
  ["month", "monthly"],
]);

const dayMilliseconds = 86400000;

export function GoalsTimeline({
  goals,
  today,
  phone,
}: {
  goals: readonly GoalListGoal[];
  today: string;
  phone: boolean;
}) {
  const t = useTranslations();
  const locale = useLocale();
  const dated: TimelineChartItem[] = [];
  const standing: TimelineChartItem[] = [];
  const currentDay = calendarDay(today);
  let earliest: number | undefined;
  let latest: number | undefined;
  let proposed = 0;
  let finished = 0;
  let undated = 0;

  for (const goal of goals) {
    const { key, title, health, period } = goal;
    if (health === "Proposed") {
      proposed++;
      continue;
    }
    if (goal.finished) {
      finished++;
      continue;
    }
    const base = {
      id: key,
      owner: { label: goal.owner, agendaLabel: goal.owner.split(" ")[0] },
      state: health
        ? {
            label: health,
            content: null,
            health: timelineHealth[healthTone(health)],
          }
        : undefined,
    };
    if (period) {
      const periods = goal.periods ?? [];
      const held = periods.filter(({ outcome }) => outcome === "held").length;
      const closed = periods.filter(({ outcome }) => outcome !== "open").length;
      standing.push({
        ...base,
        kind: "recurring",
        keyLabel: key,
        label: title,
        cadence: cadences.get(period) ?? `every ${period}`,
        periods: periods.map(({ id, label, outcome }) => ({
          id,
          label,
          appearance: periodAppearance[outcome],
        })),
        summary: closed
          ? `held ${String(held)} of ${String(closed)} periods`
          : undefined,
        next: goal.periodEnds,
      });
      continue;
    }
    const due = goalDate(goal.due, today);
    if (!due) {
      undated++;
      continue;
    }
    dated.push({
      ...base,
      kind: "span",
      label: `${key} ${title}`,
      start: goal.started,
      due,
    });
    earliest = Math.min(
      earliest ?? currentDay,
      calendarDay(goal.started ?? due),
    );
    latest = Math.max(latest ?? currentDay, calendarDay(due));
  }

  const items = [...dated, ...standing];
  const from =
    earliest === undefined
      ? undefined
      : new Date((earliest - 2) * dayMilliseconds).toISOString().slice(0, 10);
  const to =
    latest === undefined
      ? undefined
      : new Date((latest + 4) * dayMilliseconds).toISOString().slice(0, 10);
  const parts: string[] = [];
  if (proposed)
    parts.push(`${String(proposed)} proposed goal${proposed === 1 ? "" : "s"}`);
  if (finished)
    parts.push(`${String(finished)} finished goal${finished === 1 ? "" : "s"}`);
  if (undated)
    parts.push(
      `${String(undated)} goal${undated === 1 ? "" : "s"} with no deadline`,
    );

  return (
    <>
      <Figure
        name="Goals by deadline"
        table={timelineChartTable(t, items, { today, locale })}
        state={
          items.length
            ? undefined
            : {
                kind: "empty",
                message: "No goals with a deadline.",
                illustration: <TimelineChartDraft />,
              }
        }
      >
        <TimelineChart
          name="Goals"
          items={items}
          today={today}
          from={from}
          to={to}
          markers="leading"
          variant={phone ? "agenda" : "lanes"}
          agendaGroups={phone}
        />
      </Figure>
      {parts.length > 0 && (
        <p className={css.notShown}>Not shown: {parts.join(" · ")}</p>
      )}
    </>
  );
}
