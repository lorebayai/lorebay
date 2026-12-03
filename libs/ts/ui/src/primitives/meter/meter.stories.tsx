import type { Meta, StoryObj } from "@storybook/react-vite";
import { Activity, Clock, Coins, HardDrive } from "lucide-react";
import { Icon } from "../../icon";
import { MeterGauge, type MeterGaugeProps } from ".";
import { MeterStoryFrame } from "./meter-story-frame";
import styles from "./meter-stories.module.css";

const meta = {
  title: "Primitives/Meter",
  component: MeterGauge,
  tags: ["autodocs"],
  parameters: { layout: "centered" },
  args: { name: "Vendor payments budget", value: 310, max: 400 },
} satisfies Meta<typeof MeterGauge>;

export default meta;
type Story = StoryObj<typeof meta>;

const dollars = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  maximumFractionDigits: 2,
  minimumFractionDigits: 0,
});
const cents = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});
const usd = (value: number) => dollars.format(value);
const preciseUsd = (value: number) => cents.format(value);
const gb = (value: number) => `${String(value)} GB`;

const pace = {
  name: "Vendor payments budget",
  value: 310,
  max: 400,
  formatValue: preciseUsd,
  formatLabel: usd,
  context: "Over pace by $70",
  ticks: [{ value: 240, label: "Today's pace $240" }],
  end: "$400 budget",
  usedLabel: "Spent, Oct 31 to today",
} satisfies MeterGaugeProps;

const usage = {
  name: "Lorebay usage",
  value: 684,
  max: 1500,
  formatValue: preciseUsd,
  formatLabel: usd,
  label: (
    <>
      <strong>$684</strong> of $1,200 included
    </>
  ),
  context: "Nov 15 – Dec 15",
  valueText: "$684 of $1,200 included, Nov 15 – Dec 15",
  ticks: [{ value: 1200, label: "$1,200 included" }],
  end: "Usage stops at $1,500",
  usedLabel: "Used, Nov 15 – Dec 15",
  restLabel: "Left before usage stops",
} satisfies MeterGaugeProps;

const storageRange = {
  name: "Storage in Rowanfield",
  max: 60,
  formatValue: gb,
  ticks: [{ value: 50, label: "50 GB included" }],
  end: "New files stop at 60 GB",
  restLabel: "Room before new files stop",
};

const storage = {
  ...storageRange,
  value: 42,
  label: (
    <>
      <strong>42 GB</strong> stored
    </>
  ),
  valueText: "42 GB stored",
  segments: [
    { value: 24, label: "Current files here" },
    { value: 10, label: "Older versions here" },
    { value: 5, label: "Evidence copies here" },
    { value: 3, label: "Other spaces" },
  ],
} satisfies MeterGaugeProps;

function PaceTray({ reading = pace }: { reading?: MeterGaugeProps }) {
  return (
    <MeterStoryFrame title="Vendor payments budget" icon={Coins}>
      <MeterGauge {...reading} />
    </MeterStoryFrame>
  );
}

function StorageTray() {
  return (
    <MeterStoryFrame title="Storage · Rowanfield" icon={HardDrive}>
      <MeterGauge {...storage} />
    </MeterStoryFrame>
  );
}

export const Default: Story = {
  args: pace,
  render: (args) => (
    <div className={styles.stage}>
      <PaceTray reading={args} />
    </div>
  ),
};

export const Usage: Story = {
  render: () => (
    <div className={styles.stage}>
      <MeterStoryFrame title="Lorebay usage" icon={Activity}>
        <MeterGauge {...usage} />
      </MeterStoryFrame>
    </div>
  ),
};

export const PastLimit: Story = {
  render: () => (
    <div className={styles.stage}>
      <MeterStoryFrame title="Vendor payments budget" icon={Coins}>
        <MeterGauge
          name="Vendor payments budget at this rate"
          value={517}
          max={400}
          formatValue={preciseUsd}
          formatLabel={usd}
          label={
            <>
              <strong>$517</strong> by Dec 5 at this rate
            </>
          }
          context="$117 over budget"
          valueText="$517 by Dec 5 at this rate, $117 over budget"
          end="$400 budget"
          usedLabel="Up to the budget"
          overLabel="Past the budget"
        />
      </MeterStoryFrame>
    </div>
  ),
};

export const Split: Story = {
  render: () => (
    <div className={styles.stage}>
      <StorageTray />
    </div>
  ),
};

export const Draft: Story = {
  render: () => (
    <div className={styles.stage}>
      <MeterStoryFrame title="Storage · Rowanfield" icon={HardDrive}>
        <MeterGauge
          {...storageRange}
          value={0}
          label="Nothing stored yet"
          draft
        />
      </MeterStoryFrame>
    </div>
  ),
};

export const Stale: Story = {
  render: () => (
    <div className={styles.stage}>
      <MeterStoryFrame title="Lorebay usage" icon={Activity}>
        <MeterGauge {...usage} stale />
        <p className={styles.stale}>
          <Icon icon={Clock} />
          Updated 2 h ago
        </p>
      </MeterStoryFrame>
    </div>
  ),
};

export const WorstCase: Story = {
  render: () => (
    <div className={styles.stage}>
      <MeterStoryFrame title="Budgets" icon={Coins}>
        <div className={styles.budgets}>
          <MeterGauge
            name="Budget for Reconciliation helper for EMEA"
            value={1240000}
            max={1200000}
            formatValue={preciseUsd}
            context="Over by $40,000.00 on Überweisung an Müller GmbH"
            end="$1,200,000.00 budget"
            ticks={[{ value: 1100000, label: "Today's pace $1,100,000.00" }]}
          />
          <MeterGauge
            name="Q4 audit prep budget"
            value={0}
            max={41.2}
            formatValue={preciseUsd}
            context="Nothing spent yet"
          />
          <MeterGauge
            name="Supplier onboarding budget"
            value={41.2}
            max={41.2}
            formatValue={preciseUsd}
            context="All of it spent"
            end="$41.20 budget"
          />
        </div>
      </MeterStoryFrame>
    </div>
  ),
};

export const Right: Story = {
  render: () => (
    <div className={styles.rowsStage}>
      <MeterStoryFrame title="Budgets" icon={Coins}>
        <div className={styles.budgets}>
          <MeterGauge
            name="Crew launch budget"
            value={185}
            max={300}
            formatValue={preciseUsd}
            formatLabel={usd}
            form="right"
            context="Off track"
            labelWidth={12}
          />
          <MeterGauge
            name="Vendor payments budget"
            value={310}
            max={400}
            formatValue={preciseUsd}
            formatLabel={usd}
            form="right"
            context="At risk"
            labelWidth={12}
          />
        </div>
      </MeterStoryFrame>
    </div>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
  render: () => (
    <div className={styles.phone}>
      <PaceTray />
      <StorageTray />
    </div>
  ),
};
