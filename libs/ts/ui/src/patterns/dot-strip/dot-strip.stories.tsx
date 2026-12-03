import type { Meta, StoryObj } from "@storybook/react-vite";
import { DotStrip } from "./dot-strip";
import {
  DotStripExample,
  halfYear,
  healthStory,
  standingStory,
  weekly,
} from "./dot-strip-story";
import styles from "./dot-strip-stories.module.css";

const { words: weeklyWords, ...weeklyArgs } = standingStory(weekly);
const { words: halfYearWords, ...halfYearArgs } = standingStory(
  halfYear,
  "half-year",
);
const { words: healthWords, ...healthArgs } = healthStory();
const { words: longWords, ...longArgs } = standingStory(weekly, "long");

const meta = {
  title: "Patterns/Figures/DotStrip",
  component: DotStrip,
  parameters: { docs: { source: { type: "code" } } },
  args: weeklyArgs,
  render: (args) => <DotStripExample props={{ ...args, words: weeklyWords }} />,
} satisfies Meta<typeof DotStrip>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Weekly: Story = {};

export const HalfYear: Story = {
  args: halfYearArgs,
  render: (args) => (
    <DotStripExample props={{ ...args, words: halfYearWords }} />
  ),
};

export const FourteenCells: Story = {
  args: {
    cells: halfYear.slice(-14),
    word: "Held 12 of 13 weeks",
    ends: ["13 weeks ago", "This week"],
  },
  render: (args) => (
    <DotStripExample
      props={{
        ...args,
        words: (
          <>
            <strong>{args.word}</strong> · failed the week of Nov 2
          </>
        ),
      }}
    />
  ),
};

export const Health: Story = {
  args: healthArgs,
  render: (args) => (
    <DotStripExample
      props={{ ...args, words: healthWords }}
      title="Crew launch"
      health
    />
  ),
};

export const LongLabel: Story = {
  args: longArgs,
  render: (args) => <DotStripExample props={{ ...args, words: longWords }} />,
};

export const CellsOnly: Story = {
  render: () => (
    <DotStrip name={healthArgs.name} cells={healthArgs.cells} variant="cells" />
  ),
};

export const Words: Story = {
  args: { variant: "words" },
  render: (args) => (
    <div className={styles.phone}>
      <DotStripExample props={{ ...args, words: weeklyWords }} />
      <DotStripExample
        props={{ ...halfYearArgs, words: halfYearWords, variant: "words" }}
      />
      <DotStripExample
        props={{ ...healthArgs, words: healthWords, variant: "words" }}
        title="Crew launch"
        health
      />
      <DotStripExample
        props={{ ...longArgs, words: longWords, variant: "words" }}
      />
    </div>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <DotStripExample props={{ ...args, words: weeklyWords }} phone />
      <DotStripExample
        props={{ ...halfYearArgs, words: halfYearWords }}
        phone
      />
    </div>
  ),
};
