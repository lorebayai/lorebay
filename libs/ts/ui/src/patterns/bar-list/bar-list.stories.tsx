import { useTranslations } from "#translator";
import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  BookOpen,
  Coins,
  Inbox,
  Layers,
  Undo2,
  type LucideIcon,
} from "lucide-react";
import { Figure } from "../figure";
import { FigureTray } from "../figure/figure-tray-story";
import { BarList, barListTable, type BarListProps } from "./bar-list";
import styles from "./bar-list-stories.module.css";

const waiting = {
  name: "Waiting on you, by space",
  rows: [
    {
      id: "research",
      label: "Customer research",
      sublabel: "· 1 blocking",
      segments: [
        { id: "answer", label: "to answer", value: 1 },
        { id: "approve", label: "to approve", value: 1 },
        { id: "review", label: "to review", value: 1 },
        { id: "decide", label: "to decide", value: 1 },
      ],
    },
    {
      id: "ops",
      label: "Ops & support",
      segments: [{ id: "approve", label: "to approve", value: 2 }],
    },
    {
      id: "crew",
      label: "Crew launch",
      segments: [
        { id: "answer", label: "to answer", value: 1 },
        { id: "review", label: "to review", value: 1 },
      ],
    },
  ],
} satisfies BarListProps;

const flags = {
  name: "Knowledge flags in Customer research",
  rows: [
    { id: "waiting", label: "Change waiting", value: 3 },
    { id: "broken-link", label: "Broken link", value: 2 },
    { id: "review-passed", label: "Review date passed", value: 1 },
    { id: "changed", label: "Changed since marked up to date", value: 1 },
    { id: "orphaned", label: "Orphaned", value: 0 },
    { id: "unused", label: "Unused", value: 2 },
  ],
} satisfies BarListProps;

const returned = {
  name: "Returned and failed, by goal",
  legend: ["Last 30 days", "30 days before"],
  rows: [
    {
      id: "onboarding",
      label: "Crew launch",
      value: 2,
      previousValue: 0,
    },
    { id: "payments", label: "Vendor payments", value: 0, previousValue: 1 },
    { id: "crew", label: "Crew pricing page", value: 1, previousValue: 2 },
    { id: "replies", label: "Q4 customer stories", value: 0, previousValue: 1 },
    {
      id: "hiring",
      label: "Customer interview round",
      value: 0,
      previousValue: 0,
    },
    { id: "docs", label: "Crew launch webinar", value: 1, previousValue: 0 },
    { id: "unfiled", label: "Unfiled", value: 0, previousValue: 1 },
  ],
} satisfies BarListProps;

const since = {
  name: "New in Ops, by goal",
  variant: "tint",
  rows: [
    { id: "onboarding", label: "Crew launch", value: 5 },
    { id: "replies", label: "Q4 customer stories", value: 4 },
    { id: "hiring", label: "Customer interview round", value: 1 },
    { id: "outside", label: "Outside any goal", value: 1 },
  ],
} satisfies BarListProps;

const spend = {
  name: "Agent spend by goal, this month",
  unit: "money",
  rows: [
    {
      id: "close",
      label: "EMEA month-end close",
      sublabel: "· Reconciliation helper for EMEA",
      value: 1_240_000,
    },
    {
      id: "reconcile",
      label:
        "Reconcile every vendor invoice from the October and November batches before the year closes",
      value: 41.2,
    },
    { id: "muller", label: "Überweisung an Müller GmbH", value: 0 },
    { id: "check", label: "請求書の確認", value: 12.3 },
    { id: "audit", label: "Q4 audit prep", value: 16.4 },
    { id: "supplier", label: "Supplier onboarding", value: 21.7 },
    {
      id: "holiday",
      label: "Holiday rota",
      sublabel: "· no vendor reported",
      value: 9.8,
    },
    { id: "coupons", label: "Old coupons", value: 0 },
  ],
} satisfies BarListProps;

function Example({
  chart,
  title,
  trayTitle = title,
  icon,
  takeaway,
  continuation,
  rowColumn,
  valueColumn,
  defaultTableOpen,
}: {
  chart: BarListProps;
  title: string;
  trayTitle?: string;
  icon: LucideIcon;
  takeaway: string;
  continuation: string;
  rowColumn: string;
  valueColumn: string;
  defaultTableOpen?: boolean;
}) {
  const t = useTranslations();
  return (
    <FigureTray title={trayTitle} icon={icon}>
      <Figure
        name={chart.name}
        title={title}
        takeaway={takeaway}
        continuation={continuation}
        className={styles.figure}
        table={barListTable(t, chart.rows, {
          caption: chart.name,
          unit: chart.unit,
          legend: chart.legend,
          rowColumn,
          valueColumn,
        })}
        defaultTableOpen={defaultTableOpen}
      >
        <BarList {...chart} />
      </Figure>
    </FigureTray>
  );
}

const waitingExample = {
  title: "Waiting on you",
  icon: Inbox,
  takeaway: "8 wait on you.",
  continuation: "4 are in Ops.",
  rowColumn: "Space",
  valueColumn: "Waiting",
};

const flagsExample = {
  title: "Knowledge health",
  trayTitle: "Knowledge health · Customer research",
  icon: BookOpen,
  takeaway: "9 flags in Ops.",
  continuation: "3 are changes waiting.",
  rowColumn: "Flag",
  valueColumn: "Entries",
};

const returnedExample = {
  title: "Returned and failed",
  icon: Undo2,
  takeaway: "4 returned or failed in 30 days.",
  continuation: "5 in the 30 days before.",
  rowColumn: "Goal",
  valueColumn: returned.legend[0],
};

const spendExample = {
  title: "Agent spend",
  icon: Coins,
  takeaway: "$1,240,000.00 on one goal.",
  continuation: "The rest is under $42.",
  rowColumn: "Goal",
  valueColumn: "Spend",
};

const meta = {
  title: "Patterns/Figures/BarList",
  component: BarList,
  args: waiting,
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.stage}
        data-tint={args.variant === "tint" || undefined}
        data-phone={id.endsWith("--phone") || undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof BarList>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Split: Story = {
  render: (chart) => <Example chart={chart} {...waitingExample} />,
};

export const Track: Story = {
  args: flags,
  render: (chart) => <Example chart={chart} {...flagsExample} />,
};

export const Previous: Story = {
  args: returned,
  render: (chart) => <Example chart={chart} {...returnedExample} />,
};

export const WorstCase: Story = {
  args: spend,
  render: (chart) => <Example chart={chart} {...spendExample} />,
};

export const Tint: Story = {
  args: since,
  render: (chart) => (
    <Example
      chart={chart}
      title="Since you looked"
      trayTitle="Since you looked · Customer research"
      icon={Layers}
      takeaway="11 new in Ops."
      continuation="Most are in Crew launch."
      rowColumn="Goal"
      valueColumn="New"
    />
  ),
};

export const TintZero: Story = {
  args: { ...flags, variant: "tint" },
  render: (chart) => <Example chart={chart} {...flagsExample} />,
};

export const TintWorstCase: Story = {
  args: { ...spend, variant: "tint" },
  render: (chart) => <Example chart={chart} {...spendExample} />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (chart) => (
    <>
      <Example chart={chart} {...waitingExample} />
      <Example chart={returned} {...returnedExample} />
    </>
  ),
};

export const Table: Story = {
  render: (chart) => (
    <Example chart={chart} {...waitingExample} defaultTableOpen />
  ),
};
