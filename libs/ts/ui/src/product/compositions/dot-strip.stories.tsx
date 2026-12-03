import type { Meta, StoryObj } from "@storybook/react-vite";
import { DotStrip, type DotStripCell } from "../../patterns/dot-strip";
import {
  DotStripExample,
  halfYear,
  healthStory,
  standingStory,
  weekly,
} from "../../patterns/dot-strip/dot-strip-story";
import styles from "../../patterns/dot-strip/dot-strip-stories.module.css";
import { CheckPip } from "../goals/check-pips";
import { space, world } from "../story-data/world";

function withCheckPips(cells: readonly DotStripCell[]) {
  return cells.map((cell) => {
    switch (cell.appearance) {
      case "check":
        return { ...cell, indicator: <CheckPip state="passed" /> };
      case "cross":
        return { ...cell, indicator: <CheckPip state="failed" /> };
      case "open":
        return { ...cell, indicator: <CheckPip state="unchecked" /> };
      default:
        return cell;
    }
  });
}

const { words: weeklyWords, ...periods } = standingStory(weekly);
const { words: halfYearWords, ...longerPeriods } = standingStory(
  halfYear,
  "half-year",
);
const { words: longWords, ...longLabel } = standingStory(weekly, "long");
const partner = world.goals.find(({ key }) => key === "G-1");
const partnerName = partner?.name ?? "Crew launch";
const partnerTitle = `${partnerName} · ${space(partner?.space ?? "research")?.name ?? "Customer research"}`;
const { words: healthWords, ...health } = {
  ...healthStory(partner?.state === "off" ? partner.state : "off"),
  name: `${partnerName}'s health`,
};
const financeTitle = `Weekly close · ${space("ops")?.name ?? "Ops & support"}`;

const meta = {
  title: "Product/Compositions/DotStrip",
  component: DotStrip,
  parameters: { docs: { source: { type: "code" } } },
  args: periods,
  render: (args) => (
    <DotStripExample
      props={{ ...args, cells: withCheckPips(args.cells), words: weeklyWords }}
      title={financeTitle}
    />
  ),
} satisfies Meta<typeof DotStrip>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Weekly: Story = {};
export const HalfYear: Story = {
  args: longerPeriods,
  render: (args) => (
    <DotStripExample
      props={{
        ...args,
        cells: withCheckPips(args.cells),
        words: halfYearWords,
      }}
      title={financeTitle}
    />
  ),
};
export const Health: Story = {
  args: health,
  render: (args) => (
    <DotStripExample
      props={{ ...args, words: healthWords }}
      title={partnerTitle}
      health
    />
  ),
};
export const LongLabel: Story = {
  args: longLabel,
  render: (args) => (
    <DotStripExample
      props={{ ...args, cells: withCheckPips(args.cells), words: longWords }}
      title={financeTitle}
    />
  ),
};

export const Words: Story = {
  args: { variant: "words" },
  render: (args) => (
    <div className={styles.phone}>
      <DotStripExample
        props={{ ...args, words: weeklyWords }}
        title={financeTitle}
      />
      <DotStripExample
        props={{ ...longerPeriods, words: halfYearWords, variant: "words" }}
        title={financeTitle}
      />
      <DotStripExample
        props={{ ...health, words: healthWords, variant: "words" }}
        title={partnerTitle}
        health
      />
      <DotStripExample
        props={{ ...longLabel, words: longWords, variant: "words" }}
        title={financeTitle}
      />
    </div>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <DotStripExample
        props={{
          ...args,
          cells: withCheckPips(args.cells),
          words: weeklyWords,
        }}
        title={financeTitle}
        phone
      />
      <DotStripExample
        props={{
          ...longerPeriods,
          cells: withCheckPips(longerPeriods.cells),
          words: halfYearWords,
        }}
        title={financeTitle}
        phone
      />
    </div>
  ),
};
