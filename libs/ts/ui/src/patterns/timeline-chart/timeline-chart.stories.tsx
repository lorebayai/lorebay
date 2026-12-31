import type { Meta, StoryObj } from "@storybook/react-vite";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { StateChip } from "../../primitives/state-chip";
import { Tile } from "../../primitives/tile";
import { TimelineChart, type TimelineChartProps } from "./timeline-chart";
import type {
  TimelineChartItem,
  TimelineChartPeriod,
} from "./timeline-chart-data";
import { TimelineChartExample } from "./timeline-chart-story";

const onTrack = {
  label: "On track",
  content: <StateChip tone="on">On track</StateChip>,
  health: "success",
} as const;

const items: readonly TimelineChartItem[] = [
  {
    id: "refund",
    kind: "point",
    label: "Refund order #4821 in full?",
    due: "2026-11-21",
    time: "17:00",
    state: {
      label: "Waiting on you",
      content: (
        <StateChip
          leading={
            <Avatar size="xs">
              <AvatarFallback>S</AvatarFallback>
            </Avatar>
          }
        >
          Waiting on you
        </StateChip>
      ),
    },
    owner: {
      label: "Harbor",
      agendaLabel: "Harbor asks you",
      mark: <Tile size="xs" tone="tint-3" letter="H" />,
      shape: "square",
    },
  },
  {
    id: "support",
    kind: "span",
    label: "Q4 customer stories",
    due: "2026-11-27",
    owner: {
      label: "Miles Carter",
      agendaLabel: "Miles",
      mark: (
        <Avatar size="xs">
          <AvatarFallback>L</AvatarFallback>
        </Avatar>
      ),
    },
    state: onTrack,
  },
  {
    id: "close",
    kind: "weekly",
    label: "Weekly close",
    ends: ["2026-11-22", "2026-11-29", "2026-12-06", "2026-12-13"],
    owner: {
      label: "Dana Brooks",
      agendaLabel: "Dana",
      mark: (
        <Avatar size="xs">
          <AvatarFallback>D</AvatarFallback>
        </Avatar>
      ),
    },
    state: onTrack,
  },
];

const chart = {
  name: "Deadlines",
  today: "2026-11-21",
  items,
} satisfies TimelineChartProps;

const scheduled = {
  label: "Scheduled",
  content: <StateChip>Scheduled</StateChip>,
  health: "neutral",
} as const;

const datedSpans: readonly TimelineChartItem[] = [
  {
    id: "stock-count",
    kind: "span",
    label: "Count warehouse stock",
    start: "2026-11-02",
    due: "2026-11-18",
    state: {
      label: "Overdue",
      content: <StateChip tone="off">Overdue</StateChip>,
      health: "danger",
    },
  },
  {
    id: "dispatch",
    kind: "span",
    label: "Update dispatch records",
    start: "2026-11-16",
    due: "2026-11-27",
    state: {
      label: "At risk",
      content: <StateChip tone="risk">At risk</StateChip>,
      health: "warning",
    },
  },
  {
    id: "storage",
    kind: "span",
    label: "Inspect storage racks",
    start: "2026-11-23",
    due: "2026-12-10",
    state: onTrack,
  },
  {
    id: "inventory-logs",
    kind: "span",
    label: "Review regional warehouse inventory logs",
    start: "2026-12-14",
    due: "2027-01-08",
    state: scheduled,
  },
];

const weeklyClose = {
  id: "weekly-close",
  kind: "recurring",
  label: "Weekly close",
  keyLabel: "F-3",
  cadence: "weekly",
  next: "2026-11-22",
  periods: [
    { id: "week-1", label: "Week 1", appearance: "check" },
    { id: "week-2", label: "Week 2", appearance: "check" },
    { id: "week-3", label: "Week 3", appearance: "check" },
    { id: "week-4", label: "Week 4", appearance: "cross" },
    { id: "week-5", label: "Week 5", appearance: "check" },
    { id: "week-6", label: "Week 6", appearance: "check" },
    { id: "week-7", label: "Week 7", appearance: "check" },
    { id: "week-8", label: "Week 8", appearance: "open" },
  ],
  summary: "6 of 7 closed on time",
  state: onTrack,
} satisfies TimelineChartItem;

const monthlyReview = {
  id: "monthly-review",
  kind: "recurring",
  label: "Monthly inventory review",
  cadence: "monthly",
  periods: [],
  state: scheduled,
} satisfies TimelineChartItem;

const ongoingChart = {
  from: "2026-11-02",
  to: "2027-01-08",
  variant: "lanes",
  markers: "leading",
  items: [...datedSpans, weeklyClose],
} satisfies Partial<TimelineChartProps>;

const meta = {
  title: "Patterns/Figures/TimelineChart",
  component: TimelineChart,
  tags: ["autodocs"],
  args: chart,
} satisfies Meta<typeof TimelineChart>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Lanes: Story = {
  tags: ["rtl"],
  render: (args) => <TimelineChartExample chart={args} />,
};

export const Health: Story = {
  args: { markers: "health" },
  render: (args) => <TimelineChartExample chart={args} size="medium" />,
};

export const Agenda: Story = {
  args: { variant: "agenda" },
  render: (args) => <TimelineChartExample chart={args} size="agenda" />,
};

export const Empty: Story = {
  args: { items: [] },
  render: (args) => <TimelineChartExample chart={args} size="small" />,
};

export const Phone: Story = {
  ...Agenda,
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <TimelineChartExample chart={args} size="phone" title="Deadlines" />
  ),
};

export const ArabicPhone: Story = {
  ...Phone,
  tags: [],
  globals: { ...Phone.globals, direction: "rtl" },
  args: {
    ...Agenda.args,
    items: items.map((item, index) => ({
      ...item,
      label:
        [
          'مراجعة "Refund policy" مع الفريق قبل اعتماد التغييرات النهائية',
          "مراجعة سياسة الاسترداد للطلبات الكبيرة قبل إغلاق الحسابات",
          "سياسة الاسترداد",
        ][index] ?? item.label,
    })),
  },
};

export const Ongoing: Story = {
  args: ongoingChart,
  render: (args) => (
    <TimelineChartExample
      chart={args}
      size="wide"
      takeaway="The stock count is 3 days overdue."
      continuation="The weekly close ends tomorrow."
    />
  ),
};

export const OngoingWorstCase: Story = {
  name: "Ongoing worst case",
  args: {
    ...ongoingChart,
    items: [
      ...datedSpans,
      {
        ...weeklyClose,
        label:
          "Weekly reconciliation of returned inventory records across all regional warehouses before the consolidated ledger closes for the current reporting period",
        periods: Array.from(
          { length: 26 },
          (_, index): TimelineChartPeriod => ({
            id: `week-${String(index + 1)}`,
            label: `Week ${String(index + 1)}`,
            appearance: index === 25 ? "open" : "check",
          }),
        ),
        summary: "25 of 25 closed on time",
      },
      {
        ...monthlyReview,
        label:
          "Monthly review of open inventory discrepancies across all regional warehouses before the next reconciliation cycle begins for the consolidated ledger",
      },
    ],
  },
  render: (args) => (
    <TimelineChartExample
      chart={args}
      size="medium"
      takeaway="All 25 completed weeks closed on time."
      continuation="The monthly review is scheduled."
    />
  ),
};

export const OnlyOngoing: Story = {
  name: "Only ongoing",
  args: { ...ongoingChart, items: [weeklyClose, monthlyReview] },
  render: (args) => (
    <TimelineChartExample
      chart={args}
      takeaway="The weekly close ends tomorrow."
      continuation="The monthly review is scheduled."
    />
  ),
};

export const WindowsPhone: Story = {
  name: "Windows on a phone",
  args: { ...ongoingChart, variant: "agenda", agendaGroups: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <TimelineChartExample
      chart={args}
      size="phone"
      title="Deadlines"
      takeaway="The stock count is 3 days overdue."
      continuation="The weekly close ends tomorrow."
    />
  ),
};

const rowItems: readonly TimelineChartItem[] = [
  {
    id: "launch-crew",
    kind: "span",
    label: "Launch Crew",
    start: "2026-11-02",
    due: "2026-12-10",
    state: { label: "Off track", content: null, health: "danger" },
    words: [
      { text: "Waiting on you", tone: "attention" },
      { text: "Off track", tone: "danger" },
    ],
  },
  {
    id: "late-goal",
    kind: "span",
    label: "Count warehouse stock",
    start: "2026-11-02",
    due: "2026-11-18",
    lateText: "3 days late",
    state: { label: "Off track", content: null, health: "danger" },
  },
  {
    id: "at-risk-goal",
    kind: "span",
    label: "Update dispatch records",
    start: "2026-11-09",
    due: "2026-12-22",
    words: [{ text: "At risk", tone: "quiet" }],
    state: { label: "At risk", content: null, health: "warning" },
  },
  {
    id: "due-only",
    kind: "span",
    label: "Due only check-in",
    due: "2026-12-16",
  },
  {
    id: "undated-goal",
    kind: "undated",
    label: "Proposed partner guide",
    words: [{ text: "Proposed", tone: "quiet" }],
  },
  {
    id: "weekly-goal",
    kind: "recurring",
    label: "Weekly close",
    cadence: "Weekly",
    periods: weeklyClose.periods,
  },
];

export const Rows: Story = {
  tags: ["rtl"],
  args: {
    name: "Goals",
    today: "2026-11-21",
    from: "2026-11-01",
    to: "2027-01-08",
    variant: "rows",
    items: rowItems,
  },
  render: (args) => <TimelineChart {...args} />,
};

export const DatesPhone: Story = {
  name: "Dates on a phone",
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  args: {
    name: "Goals",
    today: "2026-11-21",
    variant: "dates",
    items: rowItems,
  },
  render: (args) => <TimelineChart {...args} />,
};
