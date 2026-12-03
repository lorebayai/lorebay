import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  BookOpen,
  Inbox,
  ListChecks,
  Target,
  type LucideIcon,
} from "lucide-react";
import { Figure } from "../figure";
import { FigureTray } from "../figure/figure-tray-story";
import {
  StackedBar,
  type StackedBarPart,
  type StackedBarProps,
} from "./stacked-bar";
import styles from "./stacked-bar-stories.module.css";

const requests = [
  { id: "answer", label: "to answer", count: 2 },
  { id: "approve", label: "to approve", count: 3 },
  { id: "review", label: "to review", count: 2 },
  { id: "decide", label: "to decide", count: 1 },
] satisfies StackedBarPart[];

const finance = requests.map((part) => ({
  ...part,
  count: part.id === "approve" ? 2 : 0,
}));
const health = [
  { id: "on", label: "On track", count: 3, tone: "success" },
  { id: "risk", label: "At risk", count: 2, tone: "warning" },
  { id: "off", label: "Off track", count: 1, tone: "danger" },
] satisfies StackedBarPart[];

const ended = [
  { id: "done", label: "Done", count: 42, tone: "success" },
  { id: "failed", label: "Failed", count: 2, tone: "danger" },
  { id: "canceled", label: "Canceled", count: 1, tone: "neutral" },
] satisfies StackedBarPart[];

const rowanfield = ended.map((part) => ({
  ...part,
  count: part.id === "done" ? 297 : part.count,
}));
const knowledge = [
  { id: "waiting", label: "changes waiting", count: 3 },
  { id: "links", label: "broken links", count: 2 },
  { id: "review", label: "past review date", count: 1 },
  { id: "changed", label: "changed since marked up to date", count: 1 },
  { id: "orphaned", label: "orphaned", count: 0 },
  { id: "unused", label: "unused", count: 2 },
] satisfies StackedBarPart[];

const formatter = new Intl.NumberFormat("en-US");

type ChartExample = {
  chart: StackedBarProps;
  title: string;
  icon: LucideIcon;
  figure: string;
  takeaway: string;
  continuation: string;
  column: string;
};

const waiting: ChartExample = {
  title: "Waiting on you",
  icon: Inbox,
  chart: { name: "Waiting on you", parts: requests },
  figure: "Waiting on you, by what it asks",
  takeaway: "8 wait on you.",
  continuation: "3 are approvals.",
  column: "Asks you",
};

const goals: ChartExample = {
  title: "My goals",
  icon: Target,
  chart: { name: "My goals", parts: health, variant: "state" },
  figure: "My goals, by health",
  takeaway: "3 of 6 on track.",
  continuation: "One is off track.",
  column: "Health",
};

const tasks: ChartExample = {
  title: "Tasks ended",
  icon: ListChecks,
  chart: { name: "Tasks ended", parts: ended, variant: "state" },
  figure: "Tasks ended, last 14 days",
  takeaway: "42 done.",
  continuation: "2 failed, 1 canceled.",
  column: "Ended as",
};

const knowledgeFlags: ChartExample = {
  title: "Knowledge health · Customer research",
  icon: BookOpen,
  chart: { name: "Knowledge flags in Customer research", parts: knowledge },
  figure: "Knowledge flags in Customer research",
  takeaway: "9 flags in Ops.",
  continuation: "3 are changes waiting.",
  column: "Flag",
};

function Chart({
  chart,
  title,
  icon,
  figure,
  takeaway,
  continuation,
  column,
}: ChartExample) {
  return (
    <FigureTray title={title} icon={icon}>
      <Figure
        name={figure}
        takeaway={takeaway}
        continuation={continuation}
        table={{
          caption: figure,
          columns: [
            { id: "part", label: column },
            { id: "count", label: "Count", numeric: true },
          ],
          rows: chart.parts.map(({ id, label, count }) => ({
            id,
            cells: {
              part: label.charAt(0).toUpperCase() + label.slice(1),
              count: formatter.format(count),
            },
          })),
        }}
      >
        <StackedBar {...chart} />
      </Figure>
    </FigureTray>
  );
}

const meta = {
  title: "Patterns/Figures/StackedBar",
  component: StackedBar,
  tags: ["autodocs"],
  args: waiting.chart,
  decorators: [
    (Story, { id }) => (
      <div className={styles.stage} data-frame={id.split("--").at(-1)}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof StackedBar>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ThinByKind: Story = {
  render: (chart) => <Chart {...waiting} chart={chart} />,
};

export const ThinByState: Story = {
  args: goals.chart,
  render: (chart) => <Chart {...goals} chart={chart} />,
};

export const OneSegment: Story = {
  args: { name: "Waiting on you in Ops & support", parts: finance },
  render: (chart) => (
    <Chart
      {...waiting}
      chart={chart}
      title="Waiting on you · Ops & support"
      figure={chart.name}
      takeaway="2 wait on you."
      continuation="Both are approvals."
    />
  ),
};

export const Proportion: Story = {
  args: tasks.chart,
  render: (chart) => <Chart {...tasks} chart={chart} />,
};

export const TinySegments: Story = {
  args: {
    ...tasks.chart,
    name: "Tasks ended in Rowanfield",
    parts: rowanfield,
  },
  render: (chart) => (
    <Chart
      {...tasks}
      chart={chart}
      title="Tasks ended · Rowanfield, 30 days"
      figure="Tasks ended in Rowanfield, last 30 days"
      takeaway="297 done."
    />
  ),
};

export const Draft: Story = {
  args: { parts: [] },
  render: (args) => (
    <FigureTray title={waiting.title} icon={waiting.icon}>
      <Figure
        name={args.name}
        state={{
          kind: "empty",
          message: "Nothing is waiting on you",
          illustration: <StackedBar {...args} className={styles.draft} />,
        }}
      />
    </FigureTray>
  ),
};

export const WorstCase: Story = {
  args: knowledgeFlags.chart,
  render: (chart) => <Chart {...knowledgeFlags} chart={chart} />,
};

export const TallByKind: Story = {
  args: { size: "tall" },
  render: (chart) => <Chart {...waiting} chart={chart} />,
};

export const TallByState: Story = {
  args: { ...goals.chart, size: "tall" },
  render: (chart) => <Chart {...goals} chart={chart} />,
};

export const TallNarrowCounts: Story = {
  args: { ...tasks.chart, size: "tall" },
  render: (chart) => <Chart {...tasks} chart={chart} />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <>
      <Chart {...waiting} />
      <Chart {...goals} />
    </>
  ),
};

export const CellBoundary: Story = {
  render: () => (
    <>
      {[40, 41].map((count) => (
        <Chart
          key={count}
          {...tasks}
          figure={`${String(count)} tasks ended`}
          takeaway={`${String(count - 3)} done.`}
          chart={{
            ...tasks.chart,
            parts: ended.map((part) => ({
              ...part,
              count: part.id === "done" ? count - 3 : part.count,
            })),
          }}
        />
      ))}
    </>
  ),
};

export const TallLongLabels: Story = {
  args: { ...knowledgeFlags.chart, size: "tall" },
  render: (chart) => <Chart {...knowledgeFlags} chart={chart} />,
};

export const ControlledHighlight: Story = {
  args: { highlightedPartId: "approve", legend: false },
  render: (chart) => <Chart {...waiting} chart={chart} />,
};

export const CappedCounts: Story = {
  args: {
    ...tasks.chart,
    name: "Tasks ended in Rowanfield",
    parts: rowanfield,
    cap: 99,
  },
  render: (chart) => (
    <Chart
      {...tasks}
      chart={chart}
      title="Tasks ended · Rowanfield, 30 days"
      figure="Tasks ended in Rowanfield, last 30 days"
      takeaway="297 done."
    />
  ),
};

export const TallAllTones: Story = {
  args: {
    name: "Task states",
    parts: [
      { id: "working", label: "Working", count: 1, tone: "info" },
      ...ended.map((part) => ({ ...part, count: 1 })),
      { id: "waiting", label: "Waiting", count: 1, tone: "warning" },
    ],
    size: "tall",
    variant: "state",
  },
  render: (chart) => (
    <Chart
      {...tasks}
      chart={chart}
      figure="Task states"
      takeaway="Five tasks."
      continuation="One is waiting."
    />
  ),
};
