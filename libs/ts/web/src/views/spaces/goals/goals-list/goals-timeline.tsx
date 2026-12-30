"use client";

import { useTranslations } from "#translator";
import { CheckPipsBar } from "@lorebay/ui/check-pips";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "@lorebay/ui/segmented-control";
import {
  calendarDay,
  TimelineChart,
  type TimelineChartHealth,
  type TimelineChartItem,
} from "@lorebay/ui/timeline-chart";
import { goalDate } from "../goal-page/goal-model";
import {
  goalDaysLate,
  goalLastChange,
  scopedGoalRequest,
  type GoalListGoal,
} from "./goals-list-model";
import {
  goalBarProps,
  goalCadenceWord,
  goalDaysLateWord,
  goalPeriodsSummary,
  goalRowWords,
  healthLabel,
  healthTone,
} from "./goal-words";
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

const dayMilliseconds = 86_400_000;

export function GoalsTimeline({
  goals,
  today,
  reference,
  readerId,
  phone,
  showOwner,
  showLastChange,
  compare,
  hrefFor,
  onOpenGoal,
  onShowList,
}: {
  goals: readonly GoalListGoal[];
  today: string;
  reference: string;
  readerId: string;
  phone: boolean;
  showOwner?: boolean;
  showLastChange?: boolean;
  compare: (a: string, b: string) => number;
  hrefFor: (goal: GoalListGoal) => string | undefined;
  onOpenGoal: (goal: GoalListGoal) => void;
  onShowList?: () => void;
}) {
  const t = useTranslations();
  const currentDay = calendarDay(today);

  const ordered = phone
    ? [...goals].sort((first, second) => {
        if (first.finished && second.finished) {
          const byDate = compare(
            second.finishedOn ?? "",
            first.finishedOn ?? "",
          );
          if (byDate !== 0) return byDate;
          const titleDiff = compare(first.title, second.title);
          if (titleDiff !== 0) return titleDiff;
          return compare(first.id, second.id);
        }
        if (first.finished || second.finished) return first.finished ? 1 : -1;

        const firstRepeat = Boolean(first.period);
        const secondRepeat = Boolean(second.period);
        if (firstRepeat !== secondRepeat) return firstRepeat ? 1 : -1;

        const firstDue = firstRepeat
          ? undefined
          : goalDate(first.due, reference);
        const secondDue = secondRepeat
          ? undefined
          : goalDate(second.due, reference);

        const firstLate = goalDaysLate(first, today, reference);
        const secondLate = goalDaysLate(second, today, reference);
        if (firstLate > 0 !== secondLate > 0) return firstLate > 0 ? -1 : 1;

        if (firstDue && secondDue) {
          const diff = calendarDay(firstDue) - calendarDay(secondDue);
          if (diff !== 0) return diff;
        } else if (firstDue || secondDue) {
          return firstDue ? -1 : 1;
        }

        const titleDiff = compare(first.title, second.title);
        if (titleDiff !== 0) return titleDiff;
        return compare(first.id, second.id);
      })
    : goals;

  const items: TimelineChartItem[] = ordered.map((goal) => {
    const { id, title, health, period, finished } = goal;
    const isFinished = Boolean(finished);
    const daysLate = isFinished ? 0 : goalDaysLate(goal, today, reference);
    const lateText = daysLate > 0 ? goalDaysLateWord(t, daysLate) : undefined;
    const due = isFinished
      ? goalDate(goal.finishedOn ?? goal.due, reference)
      : goalDate(goal.due, reference);
    const rawWords = goalRowWords(t, goal, readerId, daysLate, {
      timelinePhone: phone,
    });
    const offTrackText = healthLabel(t, "Off track");
    const words = rawWords
      .filter((word) => {
        if (
          !phone &&
          !isFinished &&
          due &&
          !period &&
          word.text === offTrackText
        ) {
          return false;
        }
        return true;
      })
      .map(({ text, dot, tone }) => ({
        text,
        tone: dot === false && tone === "quiet" ? undefined : tone,
        dot,
      }));
    const facts: string[] = [];
    if (showOwner && goal.owner) facts.push(goal.owner);
    if (showLastChange) {
      const lastChange = goalLastChange(goal);
      if (lastChange) facts.push(lastChange);
    }
    const request = scopedGoalRequest(goal);
    const blocked =
      !isFinished && (health === "Blocked goal" || request?.kind === "blocked");
    const bar = goalBarProps(goal);
    const beside = <CheckPipsBar states={bar.states} unit={bar.unit} />;
    const href = hrefFor(goal);
    const base = {
      id,
      label: title,
      href,
      onOpen: href
        ? () => {
            onOpenGoal(goal);
          }
        : undefined,
      finished: isFinished,
      facts: facts.length > 0 ? facts : undefined,
      blocked,
      beside,
      words,
      lateText,
      state:
        !isFinished && health
          ? {
              label: healthLabel(t, health),
              content: null,
              health: timelineHealth[healthTone(health)],
            }
          : undefined,
    };

    if (!isFinished && period) {
      const periods = (goal.periods ?? []).slice(-8);
      return {
        ...base,
        kind: "recurring",
        cadence: goalCadenceWord(t, period),
        periods: periods.map(({ id: periodId, label, outcome }) => ({
          id: periodId,
          label,
          appearance: periodAppearance[outcome],
        })),
        summary:
          periods.length > 0 ? goalPeriodsSummary(t, periods) : undefined,
        next: goal.periodEnds,
      };
    }

    if (!due) {
      return {
        ...base,
        kind: "undated",
      };
    }

    const startDay = goal.started ? calendarDay(goal.started) : undefined;
    const dueDay = calendarDay(due);
    const validStart =
      startDay !== undefined && Number.isFinite(startDay) && startDay < dueDay;

    return {
      ...base,
      kind: "span",
      start: validStart ? goal.started : undefined,
      due,
    };
  });

  let earliest: number | undefined;
  let latest: number | undefined;
  for (const item of items) {
    if (item.kind !== "span") continue;
    const dueDay = calendarDay(item.due);
    const startDay = item.start ? calendarDay(item.start) : dueDay;
    earliest = Math.min(earliest ?? currentDay, Math.min(startDay, dueDay));
    latest = Math.max(latest ?? currentDay, dueDay);
  }

  const windowFrom = Math.min(earliest ?? currentDay, currentDay) - 2;
  const windowTo = Math.max(latest ?? currentDay, currentDay) + 18;
  const from = new Date(windowFrom * dayMilliseconds)
    .toISOString()
    .slice(0, 10);
  const to = new Date(windowTo * dayMilliseconds).toISOString().slice(0, 10);

  return (
    <div className={css.timeline}>
      {phone && onShowList && (
        <div className={css.phoneViewSwitch}>
          <SegmentedControl
            size="touch"
            className={css.phoneSegmented}
            aria-label={t("web.goalPages.list.goalView")}
            value="timeline"
            onValueChange={(value) => {
              if (value === "list") onShowList();
            }}
          >
            <SegmentedControlItem value="list">
              {t("web.goalPages.list.viewList")}
            </SegmentedControlItem>
            <SegmentedControlItem value="timeline">
              {t("web.goalPages.list.viewTimeline")}
            </SegmentedControlItem>
          </SegmentedControl>
        </div>
      )}
      <TimelineChart
        name={t("web.goalPages.timeline.chartName")}
        items={items}
        today={today}
        from={from}
        to={to}
        variant={phone ? "dates" : "rows"}
      />
    </div>
  );
}
