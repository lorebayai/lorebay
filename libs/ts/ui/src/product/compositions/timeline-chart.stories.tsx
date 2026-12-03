import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  TimelineChart,
  type TimelineChartItem,
  type TimelineChartProps,
} from "../../patterns/timeline-chart";
import { TimelineChartExample } from "../../patterns/timeline-chart/timeline-chart-story";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { Tile } from "../../primitives/tile";
import { StatusLabel } from "../shared/status-label";
import { agent, person, world } from "../story-data/world";

const today = "2026-11-21";
const later = "2026-11-29";
const goalStates = {
  on: { label: "On track", health: "success" },
  risk: { label: "At risk", health: "warning" },
  off: { label: "Off track", health: "danger" },
} as const;

function goalState(state: keyof typeof goalStates) {
  return {
    ...goalStates[state],
    content: <StatusLabel object="goal" state={state} />,
  };
}

function personOwner(label: string) {
  const member = person(label);
  return {
    label,
    agendaLabel: label.split(" ")[0],
    mark: (
      <Avatar size="xs">
        <AvatarFallback>{member?.initial}</AvatarFallback>
      </Avatar>
    ),
  };
}

function requestingAgent(label: string) {
  const record = agent(label);
  return {
    label,
    agendaLabel: `${label} asks you`,
    shape: "square",
    mark: (
      <Tile
        size="xs"
        tone={
          `tint-${String(record?.tint ?? 1)}` as "tint-1" | "tint-2" | "tint-3"
        }
        letter={label.slice(0, 1)}
      />
    ),
  } as const;
}

const waiting = {
  label: "Waiting on you",
  content: (
    <StatusLabel
      object="request"
      state="waiting"
      who={world.me.name}
      viewer={world.me.name}
    />
  ),
};

const deadlineMonths: Record<string, string> = { Nov: "11", Dec: "12" };
function goalDate(date: string) {
  const [name = "", day = ""] = date.split(" ");
  return `2026-${deadlineMonths[name] ?? ""}-${day.padStart(2, "0")}`;
}

const starts: Record<string, string> = {
  "Crew launch": "2026-10-12",
  "Crew pricing page": "2026-10-19",
  "Crew launch webinar": "2026-10-26",
};
const goals = world.goals
  .map(
    (goal) =>
      ({
        id: goal.name,
        kind: "span",
        label: goal.name,
        start: starts[goal.name] ?? "2026-09-21",
        due: goalDate(goal.due),
        owner: personOwner(goal.owner),
        state: goalState(goal.state === "achieved" ? "on" : goal.state),
        space: goal.space,
      }) satisfies TimelineChartItem & { space: string },
  )
  .sort((a, b) => a.due.localeCompare(b.due));

const weekly = {
  id: "weekly-close",
  kind: "weekly",
  label: "Weekly close",
  ends: ["2026-11-22", "2026-11-29", "2026-12-06", "2026-12-13"],
  owner: personOwner("Dana Brooks"),
  state: goalState("on"),
} satisfies TimelineChartItem;

const request = world.requests.find(({ id }) => id === "r2");
if (!request) throw new Error("The timeline requires a sample request.");
const refund = {
  id: request.id,
  kind: "point",
  label: request.q,
  due: today,
  time: "17:00",
  owner: requestingAgent(request.agent),
  state: waiting,
} satisfies TimelineChartItem;

const all = [refund, ...goals.slice(0, 1), weekly, ...goals.slice(1)];
const ops = goals.filter((goal) => goal.space === "research");
const lateOps = ops.map((goal) =>
  goal.label === "Q4 customer stories"
    ? { ...goal, state: goalState("off") }
    : goal,
);
const vendor = goals.filter((goal) => goal.label === "Vendor payments");

const worst: readonly TimelineChartItem[] = [
  {
    ...refund,
    label:
      "Before we pay anything this month, can you confirm that every vendor invoice in the October and November batches has been matched against its purchase order, that the three disputed Tidewater lines are settled, and that nothing in the EMEA ledger is still marked as pending review?",
    owner: requestingAgent("Reconciliation helper for EMEA"),
  },
  {
    id: "muller",
    kind: "span",
    label: "Überweisung an Müller GmbH",
    start: "2026-10-02",
    due: "2026-11-02",
    state: goalState("off"),
    owner: personOwner("Dana Brooks"),
  },
  {
    id: "reconcile",
    kind: "span",
    label:
      "Reconcile every vendor invoice from the October and November batches before the year closes",
    start: "2026-11-19",
    due: "2026-12-09",
    state: goalState("risk"),
    owner: personOwner("Priya Nair"),
  },
  {
    id: "invoice",
    kind: "span",
    label: "請求書の確認",
    start: "2026-11-20",
    due: "2026-12-03",
    state: goalState("on"),
  },
  {
    id: "holiday",
    kind: "span",
    label: "Holiday rota 2027",
    start: "2026-11-23",
    due: "2027-01-08",
    state: goalState("on"),
    owner: personOwner("Miles Carter"),
  },
];

const chart = {
  name: "Deadlines",
  today,
  items: all,
} satisfies TimelineChartProps;
const meta = {
  title: "Product/Compositions/TimelineChart",
  component: TimelineChart,
  args: chart,
} satisfies Meta<typeof TimelineChart>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Lanes: Story = {
  render: (args) => <TimelineChartExample chart={args} />,
};

export const HealthLanes: Story = {
  args: { items: [refund, ...goals], markers: "health" },
  render: (args) => <TimelineChartExample chart={args} size="medium" />,
};

export const SingleLane: Story = {
  args: { items: vendor },
  render: (args) => (
    <TimelineChartExample
      chart={args}
      size="small"
      title="Deadlines · Ops & support"
      takeaway="Vendor payments is due in 14 d."
      continuation="Nothing else in 4 weeks."
    />
  ),
};

const overdue = {
  title: "Deadlines · Customer research",
  takeaway: "Q4 customer stories is 2 d past deadline.",
  continuation: "2 more in 4 weeks.",
};

export const OverdueLanes: Story = {
  args: { items: lateOps, today: later },
  render: (args) => (
    <TimelineChartExample chart={args} size="small" {...overdue} />
  ),
};

export const Empty: Story = {
  args: { items: [] },
  render: (args) => <TimelineChartExample chart={args} size="small" />,
};

export const WorstCase: Story = {
  args: { items: worst },
  render: (args) => (
    <TimelineChartExample
      chart={args}
      size="medium"
      takeaway="One request is due today."
      continuation="One goal is 19 d past its deadline."
    />
  ),
};

export const Agenda: Story = {
  args: { variant: "agenda", agendaLimit: 5 },
  render: (args) => <TimelineChartExample chart={args} size="agenda" />,
};

export const OverdueAgenda: Story = {
  args: { variant: "agenda", items: lateOps, today: later },
  render: (args) => (
    <TimelineChartExample chart={args} size="agenda" {...overdue} />
  ),
};

export const Phone: Story = {
  args: { items: [refund, ...ops], variant: "agenda", agendaLimit: 4 },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <TimelineChartExample chart={args} size="phone" title="Deadlines" />
  ),
};
