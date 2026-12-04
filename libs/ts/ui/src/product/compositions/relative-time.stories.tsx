import type { Meta, StoryObj } from "@storybook/react-vite";
import { BookOpen, Code } from "lucide-react";
import { Icon } from "../../icon";
import { RelativeTime } from "../../primitives/relative-time";
import {
  disconnectTime,
  minutesAgo,
  olderTime,
  storyTime,
  type TimedRow,
  Timeline,
  TimeRows,
  TimeSentences,
} from "../../primitives/relative-time/relative-time-story-layout";
import styles from "../../primitives/relative-time/relative-time-stories.module.css";
import { Tile } from "../../primitives/tile";
import { HarnessLogo } from "../agents/harness-logo";
import { CheckPip } from "../goals/check-pips";
import { StatusLabel } from "../shared/status-label";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { agent, person, space, world } from "../story-data/world";
import compositionStyles from "./relative-time-stories.module.css";

const meta = {
  title: "Product/Compositions/RelativeTime",
  parameters: { layout: "padded" },
} satisfies Meta<typeof RelativeTime>;

export default meta;
type Story = StoryObj<typeof meta>;

const taskKeys = ["T-45", "T-41", "T-38", "T-44", "T-46", "T-29"];
const opsTaskKeys = ["T-41", "T-47", "T-48", "T-46", "T-29"];
const tileTones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;
const worstTitles: Record<string, string> = {
  "T-45": "Supplier list for the 2027 freight, packaging and print vendors",
  "T-38":
    "Tidewater Print October invoice, checked line by line against PO-2026-0412",
};

function taskRows(
  keys: readonly string[],
  { worst = false, phone = false } = {},
): TimedRow[] {
  return keys.map((id) => {
    const task = world.tasks.find(({ key }) => key === id);
    if (!task) throw new Error("The date example requires a sample task.");
    const [count, unit] = task.age.split(" ");
    const factor = unit === "d" ? 1440 : unit === "h" ? 60 : 1;
    const timestamp =
      worst && id === "T-29" ? olderTime : minutesAgo(Number(count) * factor);
    return {
      id,
      title: (worst && worstTitles[id]) || task.title,
      subtitle: `${task.agent} · ${space(task.space)?.name ?? task.space}`,
      leading: (
        <Tile
          letter={task.agent.slice(0, 1)}
          tone={tileTones[agent(task.agent)?.tint ?? 1]}
        />
      ),
      timestamp,
      showTimestamp: !worst && id === (phone ? "T-46" : "T-38"),
    };
  });
}

export const Compact: Story = {
  render: () => <TimeRows heading="Tasks" rows={taskRows(taskKeys)} />,
};
export const WorstCase: Story = {
  render: () => (
    <TimeRows heading="Tasks" rows={taskRows(taskKeys, { worst: true })} />
  ),
};

function GradedFeed({ worst = false }: { worst?: boolean }) {
  const supplier = world.tasks.find(({ key }) => key === "T-45");
  const invoice = world.tasks.find(({ key }) => key === "T-38");
  const actor = agent(supplier?.agent ?? "");
  const payeeReview = person("dana");
  if (!supplier || !invoice || !actor || !payeeReview)
    throw new Error("Timestamp examples need sample tasks and their actors.");
  const scout = (
    <Tile
      letter={actor.name.slice(0, 1)}
      tone={tileTones[actor.tint]}
      size="xs"
    />
  );
  return (
    <Timeline
      sections={[
        {
          title: "Today",
          events: [
            {
              timestamp: storyTime,
              leading: scout,
              content: (
                <>
                  {supplier.agent} planned <b>{supplier.title}</b>
                </>
              ),
              subtitle: `${supplier.key} · ${space(supplier.space)?.name ?? supplier.space}`,
            },
            {
              timestamp: minutesAgo(120),
              leading: scout,
              content: (
                <>
                  {invoice.agent} asked{" "}
                  {payeeReview.name.split(" ")[0] ?? payeeReview.name} to
                  approve <b>{invoice.title}</b>
                </>
              ),
              subtitle: `${invoice.key} · ${space(invoice.space)?.name ?? invoice.space}`,
            },
          ],
        },
        {
          title: "This week",
          events: [
            {
              timestamp: Date.UTC(2026, 10, 19, 15, 10),
              leading: <CheckPip state="failed" />,
              content: "Crew launch preview opens on every partner's laptop",
              subtitle: "C-2 · Harbor",
            },
            {
              timestamp: Date.UTC(2026, 10, 18, 11, 42),
              leading: <CheckPip state="passed" />,
              content: "Refund macros in every refund reply",
              subtitle: "C-3 · Miles Carter",
            },
          ],
        },
        {
          title: "Earlier",
          events: [
            {
              timestamp: worst ? olderTime : Date.UTC(2026, 10, 14, 9, 5),
              leading: <CheckPip state="passed" />,
              content: worst
                ? "First reply within 2 hours on every ticket tagged urgent, partner or refund, across all three support queues"
                : "First reply within 2 hours",
              subtitle: "C-1 · Miles Carter",
            },
          ],
        },
      ]}
    />
  );
}

export const Graded: Story = { render: () => <GradedFeed /> };
export const GradedWorstCase: Story = { render: () => <GradedFeed worst /> };

export const OnAPhone: Story = {
  globals: { viewport: { value: "phone" } },
  render: () => (
    <PhoneStoryShell space="research" section="Tasks">
      <div className={compositionStyles.phone}>
        <TimeRows rows={taskRows(opsTaskKeys, { phone: true })} phone />
      </div>
    </PhoneStoryShell>
  ),
};

function Sentences({ worst = false }: { worst?: boolean }) {
  const policy = world.knowledge.find(({ title }) => title === "Refund policy");
  if (!policy)
    throw new Error("The date example requires a sample Knowledge entry.");
  return (
    <TimeSentences
      note="Gray means stale: nothing new for hours."
      rows={[
        {
          key: "policy",
          heading: worst
            ? "Refund policy for partner orders shipped outside the EU and the UK, with exceptions"
            : policy.title,
          leading: (
            <span className={styles.well}>
              <Icon icon={BookOpen} size="sm" />
            </span>
          ),
          sentence: (
            <>
              {policy.by} · updated{" "}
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
          key: "tide",
          heading: "Tide",
          leading: <Tile letter="T" />,
          sentence: (
            <RelativeTime
              dateTime={minutesAgo(360)}
              now={storyTime}
              timeZone="UTC"
              tooltipPrefix="Last heard"
              render={({ children, ...props }) => (
                <time {...props}>
                  <StatusLabel
                    object="agent"
                    state="quiet"
                    since={typeof children === "string" ? children : undefined}
                  />
                </time>
              )}
            />
          ),
        },
        {
          key: "cli",
          heading: (
            <>
              <HarnessLogo
                harness="codex"
                presentation="named"
                className={styles.harness}
              />{" "}
              CLI 0.97
            </>
          ),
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
  );
}

export const Sentence: Story = { render: () => <Sentences /> };
export const SentenceWorstCase: Story = { render: () => <Sentences worst /> };
