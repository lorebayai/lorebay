import type { Meta, StoryObj } from "@storybook/react-vite";
import { CheckCheck, Coins, Ellipsis } from "lucide-react";
import { Card } from "../../primitives/card";
import { IconButton } from "../../primitives/icon-button";
import { Tray, TrayHeader } from "../../primitives/tray";
import { StatFigure, type StatFigureProps } from "./stat-figure";
import styles from "./stat-figure-stories.module.css";

const spend = {
  name: "Agent spend",
  value: "$38.10",
  label: "today",
  comparison: "Above your $27.26 average",
} satisfies StatFigureProps;

const done = {
  name: "Done lately",
  variant: "pair",
  items: [
    { value: "1", label: "goal achieved" },
    { value: "4", label: "results accepted" },
  ],
  comparison: "This week, Sunday to today",
} satisfies StatFigureProps;

const money = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});
const points = [
  22.4, 31.2, 18.9, 27.5, 35.1, 12.3, 9.8, 29.6, 33.4, 41.2, 26.7, 30.5, 24.9,
  38.1,
].map((value, index) => ({
  id: `nov-${String(8 + index)}`,
  label: `Nov ${String(8 + index)}`,
  value,
  formattedValue: money.format(value),
}));

function StatTray(args: StatFigureProps) {
  return (
    <Tray className={styles.tray} data-variant={args.variant ?? "rule"}>
      <TrayHeader
        icon={args.variant === "pair" ? CheckCheck : Coins}
        heading={<h3>{args.name}</h3>}
        actions={
          <IconButton
            icon={Ellipsis}
            label={`${args.name} options`}
            size="sm"
          />
        }
      />
      <Card>
        <StatFigure {...args} />
      </Card>
    </Tray>
  );
}

const meta = {
  title: "Patterns/Figures/StatFigure",
  component: StatFigure,
  render: (args) => <StatTray {...args} />,
} satisfies Meta<StatFigureProps>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Ready: Story = { args: spend };

export const NoComparisonYet: Story = {
  args: {
    ...spend,
    value: "$12.40",
    comparison: "First week, no average yet",
  },
};

export const Zero: Story = {
  args: {
    ...spend,
    value: "$0.00",
    comparison: "No agent has reported spend today",
  },
};

export const Stale: Story = {
  args: { ...spend, state: { kind: "stale", age: "2 h" } },
};

export const LongSpend: Story = {
  args: {
    ...spend,
    value: "$1,240,000.00",
    label: "today, mostly Reconciliation helper for EMEA",
    comparison: "Above your $1,180,000.00 average",
  },
};

export const Pair: Story = { args: done };

export const LongPair: Story = {
  args: {
    ...done,
    items: [
      { value: "0", label: "goals achieved" },
      { value: "99+", label: "results accepted, many on 請求書の確認" },
    ],
  },
};

export const Trend: Story = {
  args: {
    ...spend,
    variant: "trend",
    trend: {
      name: "Agent spend, last 14 days",
      points,
      latestLabel: "Nov 21 · today",
    },
  },
};

export const Phone: Story = {
  args: spend,
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <StatTray {...args} />
      <StatTray {...done} />
    </div>
  ),
};
