import type { Meta, StoryObj } from "@storybook/react-vite";
import { Avatar, AvatarFallback } from "../../primitives/avatar";
import { StateChip } from "../../primitives/state-chip";
import { Tile } from "../../primitives/tile";
import { TimelineChart, type TimelineChartProps } from "./timeline-chart";
import type { TimelineChartItem } from "./timeline-chart-data";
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

const meta = {
  title: "Patterns/Figures/TimelineChart",
  component: TimelineChart,
  tags: ["autodocs"],
  args: chart,
} satisfies Meta<typeof TimelineChart>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Lanes: Story = {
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
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <TimelineChartExample chart={args} size="phone" title="Deadlines" />
  ),
};
