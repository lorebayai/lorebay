import { useTranslations } from "#translator";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { CheckCheck, Coins, type LucideIcon } from "lucide-react";
import { Figure, type FigureState } from "../figure";
import { FigureTray } from "../figure/figure-tray-story";
import {
  BarSeries,
  barSeriesTable,
  type BarSeriesPoint,
  type BarSeriesProps,
} from "./bar-series";
import styles from "./bar-series-stories.module.css";

const weekdays = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];

function november(values: number[], first = 8): BarSeriesPoint[] {
  return values.map((value, index) => {
    const day = first + index;
    const tick = `Nov ${String(day)}`;
    return {
      id: tick,
      value,
      tick,
      label: `${weekdays[(day - 1) % 7] ?? ""}, ${tick}`,
    };
  });
}

function incompleteLatest(points: BarSeriesPoint[]) {
  return points.map((point, index) =>
    index === points.length - 1 ? { ...point, incomplete: true } : point,
  );
}

const spend = november([
  22.4, 31.2, 18.9, 27.5, 35.1, 12.3, 9.8, 29.6, 33.4, 41.2, 26.7, 30.5, 24.9,
  38.1,
]);
const vendor = incompleteLatest(
  november([
    12, 14.6, 11.8, 15.2, 33, 9.6, 6.8, 14.9, 15.6, 21.5, 15.3, 17.6, 13.1,
    12.4,
  ]),
);
const weeks = [
  "Sep 28",
  "Oct 5",
  "Oct 12",
  "Oct 19",
  "Oct 26",
  "Nov 2",
  "Nov 9",
  "Nov 16",
].map((tick, index) => ({
  id: tick,
  tick,
  label: `Week of ${tick}`,
  value: [2, 3, 1, 4, 2, 3, 2, 4][index] ?? 0,
  incomplete: index === 7,
}));
const worst = incompleteLatest(
  november([0, 41.2, 0, 12.3, 9.8, 0, 0, 29.6, 0, 41.2, 0, 0, 24.9, 1240000]),
);
const zero = spend.map((point) => ({ ...point, value: 0 }));

const name = "Agent spend, last 14 days";
const perDay = "Agent spend per day";
const aboveAverage = "Above your $27.26 average.";
const withAverage = {
  name: perDay,
  points: incompleteLatest(spend),
  average: 27.26,
} satisfies BarSeriesProps;
const latest = {
  name: perDay,
  points: spend,
  variant: "latest",
} satisfies BarSeriesProps;

type ChartProps = {
  chart: BarSeriesProps;
  title?: string;
  icon?: LucideIcon;
  figure?: string;
  takeaway?: string;
  continuation?: string;
  periodColumn?: string;
  valueColumn?: string;
  state?: FigureState;
};

function Chart({
  chart,
  title = "Agent spend",
  icon = Coins,
  figure = name,
  takeaway = "$38.10 today, so far.",
  continuation = aboveAverage,
  periodColumn,
  valueColumn = "Agent spend",
  state,
}: ChartProps) {
  const t = useTranslations();
  return (
    <FigureTray title={title} icon={icon}>
      <Figure
        className={styles.figure}
        name={figure}
        takeaway={takeaway}
        continuation={continuation}
        table={barSeriesTable(t, chart.points, {
          caption: chart.name,
          unit: chart.unit,
          latestLabel: chart.latestLabel,
          periodColumn,
          valueColumn,
        })}
        state={state}
      >
        <BarSeries {...chart} />
      </Figure>
    </FigureTray>
  );
}

function WordCard({
  chart,
  phone = false,
}: {
  chart: BarSeriesProps;
  phone?: boolean;
}) {
  return (
    <FigureTray title="Agent spend" icon={Coins}>
      <div className={styles.row}>
        <div className={styles.stat}>
          <b>$38.10</b>
          <span>today</span>
        </div>
        <div className={styles.word}>
          <BarSeries {...chart} size="word" name={name} />
          <span>14 days</span>
        </div>
      </div>
      {phone && <p className={styles.note}>Above your $27.26 average</p>}
    </FigureTray>
  );
}

const meta = {
  title: "Patterns/Figures/BarSeries",
  component: BarSeries,
  tags: ["autodocs"],
  args: withAverage,
  decorators: [
    (Story, { id }) => (
      <div
        className={styles.stage}
        data-frame={id.split("--").at(-1)?.replace("arabic-", "")}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof BarSeries>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Average: Story = {
  render: (chart) => <Chart chart={chart} />,
};

export const Outlier: Story = {
  args: {
    name: "Vendor payments spend per day",
    points: vendor,
    average: true,
    values: "peak",
  },
  render: (chart) => (
    <Chart
      chart={chart}
      title="Vendor payments · Scout"
      figure="Vendor payments spend, last 14 days"
      takeaway="$12.40 today, so far."
      continuation="Nov 12 was the high, at $33.00."
    />
  ),
};

export const Weekly: Story = {
  args: {
    name: "Results accepted per week",
    points: weeks,
    unit: "count",
    average: true,
    latestLabel: "this week",
  },
  render: (chart) => (
    <Chart
      chart={chart}
      title="Done lately"
      icon={CheckCheck}
      figure="Results accepted, last 8 weeks"
      takeaway="4 accepted this week."
      continuation="Level with your best week."
      periodColumn="Week"
      valueColumn="Accepted"
    />
  ),
};

export const Draft: Story = {
  args: { points: zero, size: "word" },
  render: (chart) => (
    <FigureTray title="Agent spend" icon={Coins}>
      <Figure
        name={name}
        state={{
          kind: "empty",
          message: "Nothing reported yet",
          illustration: <BarSeries {...chart} className={styles.draft} />,
        }}
      />
    </FigureTray>
  ),
};

export const Stale: Story = {
  render: (chart) => (
    <Chart chart={chart} state={{ kind: "stale", age: "2 h" }} />
  ),
};

export const WorstCase: Story = {
  args: { points: worst, average: true },
  render: (chart) => (
    <Chart
      chart={chart}
      takeaway="$1,240,000.00 today, so far."
      continuation="Nearly all of it is Reconciliation helper for EMEA."
    />
  ),
};

export const Word: Story = {
  args: { size: "word" },
  render: (chart) => <WordCard chart={chart} />,
};

export const Wide: Story = { render: (chart) => <Chart chart={chart} /> };

export const Latest: Story = {
  args: { ...latest, average: undefined },
  render: (chart) => (
    <Chart
      chart={chart}
      takeaway="$38.10 today."
      continuation="Second highest in 14 days."
    />
  ),
};

export const PeriodSummary: Story = {
  args: {
    ...latest,
    average: undefined,
    latestLabel: "",
    ticks: "none",
    values: "none",
  },
  render: (chart) => <Chart chart={chart} />,
};

export const WordLatest: Story = {
  args: { ...latest, size: "word", average: undefined },
  render: (chart) => <WordCard chart={chart} />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (chart) => (
    <>
      <WordCard chart={chart} phone />
      <Chart chart={chart} />
    </>
  ),
};

export const ArabicPhone: Story = {
  render: Weekly.render,
  globals: { viewport: { value: "phone", isRotated: false }, direction: "rtl" },
  args: {
    ...Weekly.args,
    name: "سياسة الاسترداد",
    latestLabel: "هذا الأسبوع",
    points: weeks.map((week, index) => ({
      ...week,
      tick: `${String(index + 1)} نوفمبر`,
      label: `أسبوع ${String(index + 1)} نوفمبر`,
    })),
  },
};

export const IncompletePeriods: Story = {
  args: {
    points: spend.map((point, index) => ({
      ...point,
      incomplete: index >= 10,
    })),
  },
  render: (chart) => (
    <>
      <WordCard chart={chart} />
      <Chart chart={chart} />
    </>
  ),
};
