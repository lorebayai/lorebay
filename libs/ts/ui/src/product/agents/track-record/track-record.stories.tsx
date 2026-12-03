import type { Meta, StoryObj } from "@storybook/react-vite";
import { BadgeCheck, Bot } from "lucide-react";
import type { ReactNode } from "react";
import { Figure } from "../../../patterns/figure";
import { FigureTray } from "../../../patterns/figure/figure-tray-story";
import { agent } from "../../story-data/world";
import { AgentRow } from "../agent-row";
import {
  TrackRecord,
  type TrackRecordCurrentWindow,
  type TrackRecordProps,
  type TrackRecordWindow,
} from "./track-record";
import styles from "./track-record-stories.module.css";

const harbor = agent("Harbor")?.name ?? "Harbor";
const tide = agent("Tide")?.name ?? "Tide";
const reconciliation = "Reconciliation helper for EMEA";
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

const current: TrackRecordCurrentWindow = {
  firstTime: 7,
  reviewed: 9,
  returned: 2,
  declined: 0,
  failed: { count: 1, total: 11 },
  canceled: [{ count: 1, reason: "duplicate" }],
};

const previous: TrackRecordWindow = {
  firstTime: 5,
  reviewed: 8,
  returned: 3,
  declined: 1,
};

const first: TrackRecordWindow = {
  firstTime: 4,
  reviewed: 5,
  returned: 1,
  declined: 0,
};

const short: TrackRecordWindow = {
  firstTime: 2,
  reviewed: 3,
  returned: 1,
  declined: 0,
};

const large: TrackRecordWindow = {
  firstTime: 1240,
  reviewed: 1312,
  returned: 72,
  declined: 0,
};

function Stage({ children, phone }: { children: ReactNode; phone?: boolean }) {
  return (
    <div className={styles.stage} data-phone={phone || undefined}>
      {children}
    </div>
  );
}

function RecordTray({ name, ...props }: TrackRecordProps & { name: string }) {
  return (
    <FigureTray title={`Track record · ${name}`} icon={BadgeCheck}>
      <Figure name={`${name}'s track record`} title="Track record">
        <TrackRecord {...props} />
      </Figure>
    </FigureTray>
  );
}

const meta = {
  title: "Product/Agents/TrackRecord",
  component: TrackRecord,
  args: { current, previous, full: true },
  render: (args) => (
    <Stage>
      <RecordTray name={harbor} {...args} />
    </Stage>
  ),
} satisfies Meta<typeof TrackRecord>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ComparedWindows: Story = {};

export const CancellationReasons: Story = {
  args: {
    current: {
      ...current,
      failed: { count: 1, total: 16 },
      canceled: [
        { count: 1, reason: "duplicate" },
        { count: 2, reason: "not needed" },
        { count: 2, reason: "duplicate" },
      ],
    },
  },
};

export const FirstWindow: Story = {
  args: { current: first, previous: null, full: false },
  render: (args) => (
    <Stage>
      <RecordTray name={tide} {...args} />
    </Stage>
  ),
};

export const TooFewToRate: Story = {
  args: { current: short, previous: short, full: false },
  render: FirstWindow.render,
};

export const NoResults: Story = {
  args: {
    current: { firstTime: 0, reviewed: 0, returned: 0, declined: 0 },
    full: false,
  },
};

export const OnlyFailedAndCanceled: Story = {
  args: {
    current: {
      firstTime: 0,
      reviewed: 0,
      returned: 0,
      declined: 0,
      failed: { count: 3, total: 3 },
      canceled: [{ count: 2, reason: "duplicate" }],
    },
    full: true,
  },
};

export const Percentage: Story = {
  args: {
    current: { firstTime: 18, reviewed: 22, returned: 3, declined: 1 },
    previous: { firstTime: 15, reviewed: 21, returned: 5, declined: 1 },
    full: false,
  },
};

export const WorstCase: Story = {
  args: {
    current: large,
    previous: { firstTime: 980, reviewed: 1100, returned: 120, declined: 4 },
  },
  render: (args) => (
    <Stage>
      <RecordTray name={reconciliation} {...args} />
    </Stage>
  ),
};

export const InMyAgents: Story = {
  args: { variant: "line" },
  render: () => (
    <Stage>
      <FigureTray title="My agents" icon={Bot}>
        <Figure name="My agents, 3 agents">
          <div className={styles.rows}>
            {[
              { name: harbor, window: current },
              { name: tide, window: short },
              { name: reconciliation, window: large },
            ].map(({ name, window }) => (
              <AgentRow
                key={name}
                name={name}
                variant="widget"
                tone={tones[agent(name)?.tint ?? 1]}
                status={{ state: "working" }}
                activity={<TrackRecord variant="line" current={window} />}
              />
            ))}
          </div>
        </Figure>
      </FigureTray>
    </Stage>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <Stage phone>
      <RecordTray name={harbor} {...args} />
      <RecordTray name={tide} current={first} />
    </Stage>
  ),
};

export const Boundaries: Story = {
  render: () => (
    <Stage>
      <RecordTray name={tide} current={{ ...first, reviewed: 4 }} />
      <RecordTray
        name={harbor}
        current={{ ...current, reviewed: 20 }}
        previous={{ ...previous, reviewed: 19 }}
        currentLabel="Oct 23 to Nov 21"
        previousLabel="Sep 23 to Oct 22"
      />
      <RecordTray
        name={harbor}
        current={{ ...current, reviewed: 40 }}
        previous={{ ...previous, reviewed: 39 }}
      />
      <RecordTray
        name={harbor}
        current={{ ...current, reviewed: 40 }}
        previous={{ ...previous, reviewed: 41 }}
      />
    </Stage>
  ),
};
