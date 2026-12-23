import type { Meta, StoryObj } from "@storybook/react-vite";
import { BookOpen, CircleCheck, CircleX, Code } from "lucide-react";
import { Icon } from "../../icon";
import { Tile } from "../tile";
import { RelativeTime } from "./relative-time";
import {
  disconnectTime,
  minutesAgo,
  olderTime,
  storyTime,
  Timeline,
  type TimedRow,
  TimeRows,
  TimeSentences,
} from "./relative-time-story-layout";
import styles from "./relative-time-stories.module.css";

const meta = {
  title: "Primitives/RelativeTime",
  component: RelativeTime,
  tags: ["autodocs"],
  parameters: { layout: "padded" },
} satisfies Meta<typeof RelativeTime>;

export default meta;
type Story = StoryObj;

const rows = [
  {
    id: "T-45",
    title: "Supplier list",
    subtitle: "Planning · Ops & support",
    leading: <Tile letter="L" tone="tint-2" />,
    timestamp: storyTime,
  },
  {
    id: "T-41",
    title: "Refunds batch 3",
    subtitle: "Harbor · Ops & support",
    leading: <Tile letter="H" tone="tint-3" />,
    timestamp: minutesAgo(4),
  },
  {
    id: "T-38",
    title: "Tidewater invoice",
    subtitle: "Planning · Ops & support",
    leading: <Tile letter="L" tone="tint-2" />,
    timestamp: minutesAgo(120),
    showTimestamp: true,
  },
  {
    id: "T-44",
    title: "Merge discount rules",
    subtitle: "Planning · Crew launch",
    leading: <Tile letter="Q" />,
    timestamp: minutesAgo(180),
  },
  {
    id: "T-46",
    title: "Support macros",
    subtitle: "Tide · Ops & support",
    leading: <Tile letter="T" />,
    timestamp: minutesAgo(360),
  },
  {
    id: "T-29",
    title: "Crew launch preview",
    subtitle: "Harbor · Crew launch",
    leading: <Tile letter="H" tone="tint-3" />,
    timestamp: minutesAgo(1440),
  },
] as const satisfies readonly TimedRow[];

export const Compact: Story = {
  render: () => <TimeRows heading="Tasks" rows={rows} />,
};

export const WorstCase: Story = {
  render: () => (
    <TimeRows
      heading="Tasks"
      rows={rows.map((row) => {
        const overrides: Partial<Record<string, Partial<TimedRow>>> = {
          "T-45": {
            title:
              "Supplier list for the 2027 freight, packaging and print vendors",
          },
          "T-38": {
            title:
              "Tidewater Print October invoice, checked line by line against PO-2026-0412",
          },
          "T-29": { timestamp: olderTime },
        };
        return { ...row, ...overrides[row.id], showTimestamp: false };
      })}
    />
  ),
};

function ResultMark({ passed }: { passed: boolean }) {
  return (
    <span
      className={styles.eventMark}
      data-state={passed ? "passed" : "failed"}
      role="img"
      aria-label={passed ? "Passed" : "Failed"}
    >
      <Icon icon={passed ? CircleCheck : CircleX} size="sm" />
    </span>
  );
}

function GradedExample({ worst = false }: { worst?: boolean }) {
  return (
    <Timeline
      sections={[
        {
          title: "Today",
          events: [
            {
              timestamp: storyTime,
              leading: <Tile letter="L" tone="tint-2" size="xs" />,
              content: (
                <>
                  Planning added <b>Supplier list</b>
                </>
              ),
              subtitle: "T-45 · Ops & support",
            },
            {
              timestamp: minutesAgo(120),
              leading: <Tile letter="L" tone="tint-2" size="xs" />,
              content: (
                <>
                  Planning requested approval for <b>Tidewater invoice</b>
                </>
              ),
              subtitle: "T-38 · Ops & support",
            },
          ],
        },
        {
          title: "This week",
          events: [
            {
              timestamp: Date.UTC(2026, 10, 19, 15, 10),
              leading: <ResultMark passed={false} />,
              content: "Crew launch preview opens on every partner’s laptop",
              subtitle: "C-2 · Support",
            },
            {
              timestamp: Date.UTC(2026, 10, 18, 11, 42),
              leading: <ResultMark passed />,
              content: "Refund macros in every refund reply",
              subtitle: "C-3 · Operations",
            },
          ],
        },
        {
          title: "Earlier",
          events: [
            {
              timestamp: worst ? olderTime : Date.UTC(2026, 10, 14, 9, 5),
              leading: <ResultMark passed />,
              content: worst
                ? "First reply within 2 hours on every ticket tagged urgent, partner or refund, across all three support queues"
                : "First reply within 2 hours",
              subtitle: "C-1 · Operations",
            },
          ],
        },
      ]}
    />
  );
}

export const Graded: Story = {
  render: () => <GradedExample />,
};

export const GradedWorstCase: Story = {
  render: () => <GradedExample worst />,
};

export const Sentence: Story = {
  tags: ["rtl"],
  render: () => (
    <TimeSentences
      note="Gray means stale: nothing new for hours."
      rows={[
        {
          key: "policy",
          heading: "Refund policy",
          leading: (
            <span className={styles.well}>
              <Icon icon={BookOpen} size="sm" />
            </span>
          ),
          sentence: (
            <>
              Support · updated{" "}
              <RelativeTime
                dateTime={minutesAgo(120)}
                now={storyTime}
                timeZone="UTC"
                variant="sentence"
              />
            </>
          ),
        },
        {
          key: "updates",
          heading: "Updates",
          leading: <Tile letter="A" />,
          sentence: (
            <RelativeTime
              dateTime={minutesAgo(360)}
              now={storyTime}
              timeZone="UTC"
              tooltipPrefix="Last heard"
              className={styles.quiet}
              render={({ children, ...props }) => (
                <time {...props}>Quiet for {children}</time>
              )}
            />
          ),
        },
        {
          key: "cli",
          heading: "CLI 0.97",
          leading: (
            <span className={styles.well}>
              <Icon icon={Code} size="sm" />
            </span>
          ),
          sentence: (
            <>
              Disconnects{" "}
              <RelativeTime
                dateTime={disconnectTime}
                now={storyTime}
                timeZone="UTC"
                variant="sentence"
              />
            </>
          ),
        },
      ]}
    />
  ),
};

export const OnPhone: Story = {
  tags: ["rtl"],
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <TimeRows
      phone
      rows={[
        rows[1],
        {
          id: "T-47",
          title: "Interview follow-up emails",
          subtitle: "Harbor · Customer research",
          leading: <Tile letter="H" tone="tint-3" />,
          timestamp: minutesAgo(20),
        },
        {
          id: "T-48",
          title: "Book story review calls",
          subtitle: "Harbor · Customer research",
          leading: <Tile letter="H" tone="tint-3" />,
          timestamp: minutesAgo(180),
        },
        { ...rows[4], showTimestamp: true },
        rows[5],
      ]}
    />
  ),
};
