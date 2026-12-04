import { BarSeries } from "../../../patterns/bar-series";
import { Figure } from "../../../patterns/figure";
import { StackedBar } from "../../../patterns/stacked-bar";
import styles from "./at-work-now.module.css";

const outcomes = [
  { id: "done", label: "Done", tone: "success" },
  { id: "failed", label: "Failed", tone: "danger" },
  { id: "canceled", label: "Canceled", tone: "neutral" },
] as const;
const figureName = "Tasks ended, last 14 days";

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

export function TasksEnded({ days }: { days: readonly AtWorkNowDay[] }) {
  if (!days.length) return null;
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
    a.date.localeCompare(b.date),
  );
  const ended = total(totals);

  return (
    <Figure
      className={styles.history}
      name={figureName}
      takeaway={`${String(ended)} ${ended === 1 ? "task" : "tasks"} ended.`}
      continuation={`${String(totals.failed)} failed, ${String(totals.canceled)} canceled.`}
      table={{
        caption: figureName,
        columns: [
          { id: "day", label: "Day" },
          ...outcomes.map(({ id, label }) => ({ id, label, numeric: true })),
        ],
        rows: daily.map(({ date, label, done, failed, canceled }) => ({
          id: date,
          cells: { day: label, done, failed, canceled },
        })),
      }}
    >
      <div className={styles.plots}>
        <BarSeries
          name="Tasks ended per day"
          points={daily.map((day) => {
            const breakdown = outcomes
              .filter(({ id }) => day[id] > 0)
              .map(({ id }) => `${String(day[id])} ${id}`)
              .join(", ");
            return {
              id: day.date,
              tick: day.label,
              label: `${day.label} · ${breakdown || "none"}`,
              value: total(day),
            };
          })}
          unit="count"
          values="peak"
        />
        <StackedBar
          name="Tasks ended, by how they ended"
          variant="state"
          parts={outcomes.map(({ id, label, tone }) => ({
            id,
            label,
            tone,
            count: totals[id],
          }))}
        />
      </div>
    </Figure>
  );
}
