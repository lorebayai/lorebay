import { useTranslations } from "#translator";
import { Figure, type FigureState } from "@lorebay/ui/figure";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { BookOpen, Eye, type LucideIcon } from "lucide-react";
import { FigureTray } from "../figure/figure-tray-story";
import {
  AgeHistogram,
  ageHistogramTable,
  countWaitAges,
  type AgeHistogramCounts,
  type AgeHistogramProps,
} from "./age-histogram";
import styles from "./age-histogram-stories.module.css";

const name = "To review, by how long each has waited";
const chartName = "To review, by wait";
const ready = countWaitAges([180, 480, 1440, 1500, 2880, 7200]);
const one = countWaitAges([7200]);
const zero = countWaitAges([]);
const worst = {
  today: 140,
  oneToThreeDays: 0,
  fourToSevenDays: 1,
  older: 1240,
} satisfies AgeHistogramCounts;
const worstTakeaway = {
  takeaway: "1,381 results to review.",
  continuation:
    "The oldest, from Reconciliation helper for EMEA, has waited 41 d.",
};

function Example({
  chart,
  title = "To review",
  trayTitle = title,
  icon = Eye,
  figureName = name,
  takeaway = "6 results to review.",
  continuation = "The oldest has waited 5 d.",
  valueColumn = "Results",
  state,
}: {
  chart: AgeHistogramProps;
  title?: string;
  trayTitle?: string;
  icon?: LucideIcon;
  figureName?: string;
  takeaway?: string;
  continuation?: string;
  valueColumn?: string;
  state?: FigureState;
}) {
  const t = useTranslations();
  return (
    <FigureTray title={trayTitle} icon={icon}>
      <Figure
        title={title}
        name={figureName}
        takeaway={takeaway}
        continuation={continuation}
        table={ageHistogramTable(t, chart.counts, valueColumn)}
        state={state}
      >
        <AgeHistogram {...chart} />
      </Figure>
    </FigureTray>
  );
}

const meta = {
  title: "Patterns/Figures/AgeHistogram",
  component: AgeHistogram,
  tags: ["autodocs"],
  args: { name: chartName, counts: ready },
  decorators: [
    (Story, { id }) => (
      <div
        className={styles.stage}
        data-phone={id.endsWith("--phone") || undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof AgeHistogram>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Ready: Story = {
  render: (chart) => <Example chart={chart} />,
};

export const OneItem: Story = {
  args: { counts: one },
  render: (chart) => (
    <Example
      chart={chart}
      takeaway="1 result to review."
      continuation="It has waited 5 d."
    />
  ),
};

export const TwoBucketsEmpty: Story = {
  args: {
    name: "Changes waiting, by wait",
    counts: countWaitAges([180, 480, 1440]),
  },
  render: (chart) => (
    <Example
      chart={chart}
      title="Knowledge health"
      trayTitle="Knowledge health · Customer research"
      icon={BookOpen}
      figureName="Changes waiting in Ops, by how long"
      takeaway="3 changes waiting."
      continuation="None older than 3 d."
      valueColumn="Changes"
    />
  ),
};

export const Empty: Story = {
  args: { counts: zero },
  render: (chart) => (
    <Example
      chart={chart}
      state={{
        kind: "empty",
        message: (
          <span className={styles.emptyMessage}>
            Nothing waiting for review
          </span>
        ),
      }}
    />
  ),
};

export const WorstCase: Story = {
  args: { counts: worst },
  render: (chart) => <Example chart={chart} {...worstTakeaway} />,
};

export const Compact: Story = {
  args: { variant: "compact", oldest: "5 d" },
  render: (chart) => <Example chart={chart} />,
};

export const CompactOneItem: Story = {
  args: { variant: "compact", counts: one, oldest: "5 d" },
  render: (chart) => (
    <Example
      chart={chart}
      takeaway="1 result to review."
      continuation="It has waited 5 d."
    />
  ),
};

export const WordsOnly: Story = {
  args: { variant: "words", oldest: "5 d" },
  render: (chart) => <Example chart={chart} />,
};

export const SomeBucketsEmpty: Story = {
  args: {
    variant: "words",
    counts: { today: 2, oneToThreeDays: 3, fourToSevenDays: 1, older: 0 },
    oldest: "5 d",
  },
  render: (chart) => <Example chart={chart} />,
};

export const AllEmpty: Story = {
  args: { counts: zero },
};

export const CompactWorstCase: Story = {
  args: { variant: "compact", counts: worst, oldest: "41 d" },
  render: (chart) => <Example chart={chart} {...worstTakeaway} />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone" } },
  args: { variant: "compact", oldest: "5 d" },
  render: (chart) => <Example chart={chart} />,
};

function DraftExample({ chart }: { chart: AgeHistogramProps }) {
  const t = useTranslations();
  return (
    <>
      <FigureTray title="To review" icon={Eye}>
        <Figure
          name={name}
          table={ageHistogramTable(t, chart.counts, "Results")}
        >
          <AgeHistogram {...chart} variant="bars" />
        </Figure>
      </FigureTray>
      <FigureTray title="To review" icon={Eye}>
        <Figure
          name={name}
          table={ageHistogramTable(t, chart.counts, "Results")}
        >
          <AgeHistogram {...chart} variant="compact" />
        </Figure>
      </FigureTray>
    </>
  );
}

export const Draft: Story = {
  args: { counts: zero },
  render: (chart) => <DraftExample chart={chart} />,
};
