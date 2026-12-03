import type { Meta, StoryObj } from "@storybook/react-vite";
import { Card } from "../../../primitives/card";
import { pageLoadReadingSets, pricingThroughput } from "../../story-data/world";
import { TargetReadings } from "./target-readings";
import { targetReadingsExample } from "./target-readings.examples";
import styles from "./target-readings-stories.module.css";

const meta = {
  title: "Product/Goals/TargetReadings",
  component: TargetReadings,
  parameters: { layout: "padded" },
  render: (args) => (
    <Card className={styles.frame}>
      <TargetReadings {...args} />
    </Card>
  ),
} satisfies Meta<typeof TargetReadings>;

export default meta;
type Story = StoryObj<typeof meta>;

const sets = pageLoadReadingSets;
const { readings: throughput, ...throughputTerms } = pricingThroughput;

export const IndependentReadings: Story = {
  args: targetReadingsExample(sets.independent),
};

export const ClaimedReadings: Story = {
  args: targetReadingsExample(sets.claimed),
};

export const Mixed: Story = { args: targetReadingsExample(sets.all) };

export const Met: Story = { args: targetReadingsExample(sets.met) };

export const RegressionAfterMeeting: Story = {
  args: targetReadingsExample(sets.regression),
};

export const SingleReading: Story = {
  args: targetReadingsExample(sets.single),
};

export const SameTimeReadings: Story = {
  args: targetReadingsExample(sets.sameTime),
};

export const NearTimeReadings: Story = {
  args: targetReadingsExample(sets.nearTime),
};

export const FortyReadings: Story = {
  args: targetReadingsExample(sets.forty),
};

export const ReadingsLeftOut: Story = {
  args: targetReadingsExample(sets.latestHundred.readings, {
    readingsLeftOut: sets.latestHundred.leftOut,
  }),
};

export const PassBeforeLatestHundred: Story = {
  args: targetReadingsExample(sets.passBeforeLatestHundred.readings, {
    readingsLeftOut: sets.passBeforeLatestHundred.leftOut,
  }),
};

export const LongUnit: Story = {
  args: targetReadingsExample(throughput, throughputTerms),
};

export const EarlierVersionOtherUnit: Story = {
  args: targetReadingsExample(sets.otherUnit.readings, {
    unit: sets.otherUnit.unit,
    target: sets.otherUnit.target,
    baseline: sets.otherUnit.baseline,
  }),
};

export const NoReadingYet: Story = {
  args: targetReadingsExample([], { version: 1 }),
};

export const ClearedByChange: Story = {
  args: targetReadingsExample(sets.all, { version: 3 }),
};

export const Phone: Story = {
  args: targetReadingsExample(sets.all),
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Card className={styles.phone}>
      <TargetReadings {...args} />
    </Card>
  ),
};

export const Dark: Story = {
  args: targetReadingsExample(sets.all),
  globals: { theme: "dark" },
};
