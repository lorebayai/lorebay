import { useTranslations } from "#translator";
import type { Translate } from "../../../../messages";
import { useFormats } from "../../../format";
import { BarSeries } from "../../../patterns/bar-series";
import { Figure } from "../../../patterns/figure";
import { StackedBar } from "../../../patterns/stacked-bar";
import styles from "./at-work-now.module.css";

const outcomes = [
  { id: "done", tone: "success" },
  { id: "failed", tone: "danger" },
  { id: "canceled", tone: "neutral" },
] as const;

export interface AtWorkNowDay {
  spaceId: string;
  /** ISO calendar date. */
  date: string;
  label: string;
  done: number;
  failed: number;
  canceled: number;
}

type Outcome = (typeof outcomes)[number]["id"];
type Counts = Record<Outcome, number>;
const total = ({ done, failed, canceled }: Counts) => done + failed + canceled;
const emptyCounts = (): Counts => ({ done: 0, failed: 0, canceled: 0 });

function outcomeLabel(t: Translate, id: Outcome) {
  switch (id) {
    case "done":
      return t("ui.widgets.atWorkNow.outcomeDone");
    case "failed":
      return t("ui.widgets.atWorkNow.outcomeFailed");
    case "canceled":
      return t("ui.widgets.atWorkNow.outcomeCanceled");
  }
}

function outcomeCount(t: Translate, id: Outcome, count: number) {
  switch (id) {
    case "done":
      return t("ui.widgets.atWorkNow.countDone", { count });
    case "failed":
      return t("ui.widgets.atWorkNow.countFailed", { count });
    case "canceled":
      return t("ui.widgets.atWorkNow.countCanceled", { count });
  }
}

export function TasksEnded({ days }: { days: readonly AtWorkNowDay[] }) {
  const t = useTranslations();
  const format = useFormats();
  if (!days.length) return null;
  const figureName = t("ui.widgets.atWorkNow.tasksEndedName");
  const byDate = new Map<string, Omit<AtWorkNowDay, "spaceId">>();
  const totals = emptyCounts();
  for (const { date, label, ...counts } of days) {
    const day = byDate.get(date) ?? { date, label, ...emptyCounts() };
    for (const { id } of outcomes) {
      day[id] += counts[id];
      totals[id] += counts[id];
    }
    byDate.set(date, day);
  }
  const daily = [...byDate.values()].sort((a, b) =>
    a.date < b.date ? -1 : a.date > b.date ? 1 : 0,
  );
  const ended = total(totals);

  return (
    <Figure
      className={styles.history}
      name={figureName}
      takeaway={t("ui.widgets.atWorkNow.tasksEndedTakeaway", { count: ended })}
      continuation={t("ui.widgets.atWorkNow.tasksEndedContinuation", {
        failedCount: totals.failed,
        failed: format.number(totals.failed),
        canceledCount: totals.canceled,
        canceled: format.number(totals.canceled),
      })}
      table={{
        caption: figureName,
        columns: [
          { id: "day", label: t("ui.widgets.atWorkNow.dayColumn") },
          ...outcomes.map(({ id }) => ({
            id,
            label: outcomeLabel(t, id),
            numeric: true,
          })),
        ],
        rows: daily.map(({ date, label, done, failed, canceled }) => ({
          id: date,
          cells: { day: label, done, failed, canceled },
        })),
      }}
    >
      <div className={styles.plots}>
        <BarSeries
          name={t("ui.widgets.atWorkNow.tasksEndedPerDay")}
          points={daily.map((day) => {
            const parts = outcomes
              .filter(({ id }) => day[id] > 0)
              .map(({ id }) => outcomeCount(t, id, day[id]));
            return {
              id: day.date,
              tick: day.label,
              label: t("ui.widgets.atWorkNow.dayBreakdown", {
                day: day.label,
                breakdown: parts.length
                  ? format.list(parts, "comma")
                  : t("ui.widgets.atWorkNow.none"),
              }),
              value: total(day),
            };
          })}
          unit="count"
          values="peak"
        />
        <StackedBar
          name={t("ui.widgets.atWorkNow.tasksEndedByOutcome")}
          variant="state"
          parts={outcomes.map(({ id, tone }) => ({
            id,
            label: outcomeLabel(t, id),
            tone,
            count: totals[id],
          }))}
        />
      </div>
    </Figure>
  );
}
