import { useTranslations } from "#translator";
import { Figure, type FigureState } from "@lorebay/ui/figure";
import {
  LineChart,
  LineChartDraft,
  lineChartTable,
  type LineChartProps,
} from "@lorebay/ui/line-chart";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Coins, HardDrive } from "lucide-react";
import { FigureTray } from "../figure/figure-tray-story";
import styles from "./line-chart-stories.module.css";

const currency = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});
const wholeDollars = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 0,
});
const storageUnits = new Intl.NumberFormat("en-US", {
  maximumFractionDigits: 1,
});
const gb = (value: number) => `${storageUnits.format(value)} GB`;
const daily = [
  11.8, 14.2, 15.1, 13.6, 14.4, 15.3, 12.2, 12, 14.6, 11.8, 15.2, 33, 9.6, 6.8,
  14.9, 15.6, 21.5, 15.3, 17.6, 13.1, 12.4,
];
const budgetPoints = [{ id: "2026-10-31", label: "Oct 31", value: 0 }];
let cumulative = 0;
for (const [index, value] of daily.entries()) {
  cumulative += value;
  const day = index + 1;
  budgetPoints.push({
    id: `2026-11-${String(day).padStart(2, "0")}`,
    label: `Nov ${String(day)}`,
    value: Math.round(cumulative * 100) / 100,
  });
}

const budget = {
  name: "Vendor payments budget",
  points: budgetPoints,
  step: true,
  span: 35,
  endDate: "Dec 5",
  pace: { value: 400, label: "$400 budget" },
  end: { value: "$310", label: "Over pace by $70" },
  formatValue: (value) => currency.format(value),
  formatLabel: (value) => wholeDollars.format(value),
} satisfies LineChartProps;

const storage = {
  name: "Storage in Customer research",
  points: [27, 28.5, 29, 30.5, 32, 33, 34.5, 36, 37, 38.5, 40.5, 42].map(
    (value, index) => ({
      id: `week-${String(index - 11)}`,
      label:
        [
          "Sep 5",
          "Sep 12",
          "Sep 19",
          "Sep 26",
          "Oct 3",
          "Oct 10",
          "Oct 17",
          "Oct 24",
          "Oct 31",
          "Nov 7",
          "Nov 14",
          "Nov 21",
        ][index] ?? "",
      value,
    }),
  ),
  projection: [
    "Nov 28",
    "Dec 5",
    "Dec 12",
    "Dec 19",
    "Dec 26",
    "Jan 2",
    "Jan 9",
    "Jan 16",
    "Jan 23",
    "Jan 30",
    "Feb 6",
    "Feb 13",
  ].map((label, index) => ({
    id: `week-${String(index + 1)}`,
    label,
    value: 43.5 + 1.5 * index,
  })),
  references: [{ id: "limit", value: 60, label: "New files stop at 60 GB" }],
  end: { value: "42 GB", label: "stored now" },
  formatValue: gb,
  meter: {
    max: 60,
    of: "stored",
    context: "New files stop at 60 GB",
    usedLabel: "Stored now",
  },
} satisfies LineChartProps;

function Budget({
  chart,
  state,
  takeaway = "$310 of $400 spent.",
  continuation = "60% of the time is gone.",
  title = budget.name,
}: {
  chart: LineChartProps;
  state?: FigureState;
  takeaway?: string;
  continuation?: string;
  title?: string;
}) {
  const t = useTranslations();
  return (
    <FigureTray title={title} icon={Coins}>
      <Figure
        name={
          title === budget.name
            ? "Vendor payments budget, Oct 31 to Dec 5"
            : title
        }
        takeaway={takeaway}
        continuation={continuation}
        table={lineChartTable(t, chart, { valueColumn: "Spent" })}
        state={state}
      >
        <LineChart {...chart} />
      </Figure>
    </FigureTray>
  );
}

function Storage({ chart }: { chart: LineChartProps }) {
  const t = useTranslations();
  return (
    <FigureTray title="Storage · Customer research" icon={HardDrive}>
      <Figure
        name="Storage in Ops, 12 weeks back and 12 ahead"
        takeaway="42 GB stored."
        continuation="At 1.5 GB a week, 60 GB around Feb 13."
        table={lineChartTable(t, chart, {
          dateColumn: "Week",
          valueColumn: "Stored",
        })}
      >
        <LineChart {...chart} />
      </Figure>
    </FigureTray>
  );
}

const meta = {
  title: "Patterns/Figures/LineChart",
  component: LineChart,
  tags: ["autodocs"],
  args: budget,
  decorators: [
    (Story, { id }) => (
      <div
        className={styles.stage}
        data-size={
          id.endsWith("--wide")
            ? "wide"
            : id.endsWith("phone")
              ? "phone"
              : id.endsWith("--meter")
                ? "meter"
                : undefined
        }
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<LineChartProps>;

export default meta;
type Story = StoryObj<typeof meta>;

export const GoalBudget: Story = {
  render: (chart) => <Budget chart={chart} />,
};

export const StorageProjection: Story = {
  args: {
    ...storage,
    step: false,
    span: undefined,
    pace: undefined,
    endDate: undefined,
    formatLabel: gb,
  },
  render: (chart) => <Storage chart={chart} />,
};

export const Draft: Story = {
  args: { points: [] },
  render: (chart) => (
    <Budget
      chart={chart}
      state={{
        kind: "empty",
        message: "No spend on this goal yet",
        illustration: <LineChartDraft />,
      }}
    />
  ),
};

export const Stale: Story = {
  render: (chart) => (
    <Budget chart={chart} state={{ kind: "stale", age: "2 h" }} />
  ),
};

export const Wide: Story = {
  render: (chart) => <Budget chart={chart} />,
};

export const Meter: Story = {
  args: { variant: "meter" },
  render: (chart) => (
    <>
      <Budget chart={chart} />
      <Storage chart={{ ...storage, variant: "meter" }} />
    </>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone" } },
  args: { variant: "compact" },
  render: (chart) => (
    <>
      <Budget chart={chart} />
      <Storage chart={{ ...storage, variant: "compact" }} />
    </>
  ),
};

export const ArabicPhone: Story = {
  globals: { viewport: { value: "phone" }, direction: "rtl" },
  args: {
    ...budget,
    name: "سياسة الاسترداد",
    points: budget.points.map((point, index) => ({
      ...point,
      label: index === 0 ? "31 أكتوبر" : `${String(index)} نوفمبر`,
    })),
    endDate: "5 ديسمبر",
    pace: { value: 400, label: "الميزانية" },
    end: { value: "$310", label: "تجاوز الوتيرة" },
  },
  render: (chart) => <Budget chart={chart} />,
};

export const WorstCase: Story = {
  args: {
    ...budget,
    name: "Reconciliation for EMEA and Müller GmbH",
    variant: "compact",
    points: [
      { id: "open", label: "Nov 17", value: 0 },
      { id: "partial", label: "Nov 18", value: 310000 },
      { id: "latest", label: "Nov 21", value: 1240000 },
    ],
    span: 12,
    pace: { value: 1200000, label: "$1,200,000 budget" },
    end: { value: "$1,240,000", label: "Over pace by $1,040,000" },
    endDate: "Dec 5",
  },
  render: (chart) => (
    <Budget
      chart={chart}
      title={chart.name}
      takeaway="$1,240,000 of $1,200,000 spent."
      continuation="17% of the time is gone."
    />
  ),
};
