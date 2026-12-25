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
import { healthKeys, periodCode } from "./goal-words";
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
            label: t(healthKeys[health]),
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
        cadence: t("web.goalPages.timeline.cadence", {
          code: periodCode(period),
          value: period,
        }),
        periods: periods.map(({ id, label, outcome }) => ({
          id,
          label,
          appearance: periodAppearance[outcome],
        })),
        summary: closed
          ? t("web.goalPages.timeline.heldPeriods", { held, closed })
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
    parts.push(
      t("web.goalPages.timeline.proposedGoals", { count: proposed }),
    );
  if (finished)
    parts.push(
      t("web.goalPages.timeline.finishedGoals", { count: finished }),
    );
  if (undated)
    parts.push(t("web.goalPages.timeline.undatedGoals", { count: undated }));

  return (
    <>
      <Figure
        name={t("web.goalPages.timeline.figureName")}
        table={timelineChartTable(t, items, { today, locale })}
        state={
          items.length
            ? undefined
            : {
                kind: "empty",
                message: t("web.goalPages.timeline.empty"),
                illustration: <TimelineChartDraft />,
              }
        }
      >
        <TimelineChart
          name={t("web.goalPages.timeline.chartName")}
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
        <p className={css.notShown}>
          {t("web.goalPages.timeline.notShown", { items: parts.join(" · ") })}
        </p>
      )}
    </>
  );
}
