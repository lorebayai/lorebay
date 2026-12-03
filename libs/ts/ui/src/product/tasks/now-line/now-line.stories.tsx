import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks } from "lucide-react";
import { useId, useState } from "react";
import { Button } from "../../../primitives/button";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { cx } from "../../../styles/cx";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space, world } from "../../story-data/world";
import { minute, useElapsedMinutes } from "./elapsed-minutes";
import { NowLine, type NowLineProps } from "./now-line";
import styles from "./now-line-stories.module.css";

const task = world.tasks.find(({ key }) => key === "T-41");
if (!task)
  throw new Error(
    "The activity line needs the shared task to describe what is happening now.",
  );
const refundTask = task;
const taskSpace = space(refundTask.space);
const people = world.people
  .filter(({ id }) => id === "dana" || id === "elena")
  .map(({ id, initial }) => ({ id, initials: initial }))
  .reverse();
const presence = { label: "Dana, Elena here", people };

const frames = [
  "Starting",
  "Working",
  "Quiet",
  "Waiting",
  "Ended",
  "Dana, Elena here",
] as const;
type Frame = (typeof frames)[number];

function frameProps(frame: Frame, minutes: number): NowLineProps {
  switch (frame) {
    case "Starting":
      return {
        state: "working",
        what: "Picked this up and is reading the orders",
        timing: { kind: "fixed", label: "just now", lastChange: "—" },
        steps: { current: 1, total: 5 },
      };
    case "Working":
    case "Dana, Elena here":
      return {
        state: "working",
        what: refundTask.now,
        timing: { kind: "elapsed", started: "Nov 20", minutes },
        steps: { current: 3, total: 5 },
        presence: frame === "Dana, Elena here" ? presence : undefined,
      };
    case "Quiet":
      return {
        state: "quiet",
        since: "40 min",
        what: `Last: ${refundTask.now}`,
        timing: {
          kind: "fixed",
          label: "No change for 40 min",
          lastChange: "40 min ago",
        },
        steps: { current: 3, total: 5 },
      };
    case "Waiting":
      return {
        state: "waiting",
        who: world.me.name,
        viewer: world.me.name,
        what: "Refund order #4821 in full?",
        timing: { kind: "fixed", label: "1 d", lastChange: "—" },
        steps: { current: 3, total: 5 },
      };
    case "Ended":
      return {
        state: "done",
        what: "Matched all 24 orders",
        timing: {
          kind: "fixed",
          label: "Done in 1 d",
          gridTime: "1 d",
          lastChange: "just now",
        },
        steps: { current: 5, total: 5 },
      };
  }
}

function TaskTray({
  phone = false,
  ...props
}: NowLineProps & { phone?: boolean }) {
  const heading =
    props.variant === "grid"
      ? "Task canvas head"
      : props.variant === "steps"
        ? "Task, with steps"
        : "Task";
  return (
    <Tray>
      <TrayHeader icon={ListChecks} heading={<h2>{heading}</h2>} />
      <Card className={cx(styles.card, phone && styles.phoneCard)}>
        <div className={styles.task}>
          <h3>{refundTask.title}</h3>
          {!phone && (
            <>
              <span className={styles.taskKey}>{refundTask.key}</span>
              <span>
                {taskSpace?.name} · {refundTask.agent}
              </span>
            </>
          )}
        </div>
        <NowLine {...props} />
      </Card>
    </Tray>
  );
}

function PhoneTask(props: NowLineProps) {
  return (
    <PhoneStoryShell space="research" section="Tasks" tab="Spaces" inbox={3}>
      <TaskTray {...props} phone />
    </PhoneStoryShell>
  );
}

function FramePreview({ initial = "Working" }: { initial?: Frame }) {
  const [frame, setFrame] = useState<Frame>(initial);
  const [changedAt, setChangedAt] = useState(() => Date.now() - 4 * minute);
  const minutes = useElapsedMinutes(changedAt);
  const id = useId();
  const props = frameProps(frame, minutes);
  return (
    <div className={styles.story}>
      <div className={styles.selector}>
        <span className={styles.selectorLabel} id={id}>
          Frame
        </span>
        <SegmentedControl
          aria-labelledby={id}
          className={styles.segments}
          value={frame}
          onValueChange={(value) => {
            const selected = frames.find((name) => name === value);
            if (selected) setFrame(selected);
          }}
        >
          {frames.map((name) => (
            <SegmentedControlItem
              className={styles.segment}
              key={name}
              value={name}
            >
              {name}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
        <Button
          size="sm"
          variant="secondary"
          onClick={() => {
            setChangedAt((previous) => previous - minute);
          }}
        >
          Skip a minute
        </Button>
      </div>
      <div className={styles.forms}>
        <div className={styles.stage}>
          <TaskTray {...props} />
        </div>
        <div className={styles.stage}>
          <TaskTray {...props} variant="grid" />
        </div>
        <div className={styles.stage}>
          <TaskTray {...props} variant="steps" />
        </div>
        <PhoneTask {...props} />
      </div>
      <span className={styles.visuallyHidden} role="status">
        {frame === "Dana, Elena here"
          ? "Dana and Elena are here"
          : `${frame} frame`}
      </span>
    </div>
  );
}

function LivePhone() {
  const [changedAt] = useState(() => Date.now() - 4 * minute);
  return (
    <PhoneTask
      state="working"
      what={refundTask.now}
      timing={{ kind: "elapsed", started: "Nov 20", lastChangedAt: changedAt }}
    />
  );
}

const meta = {
  title: "Product/Tasks/NowLine",
  component: NowLine,
} satisfies Meta<typeof NowLine>;

export default meta;
type Story = StoryObj;

export const Working: Story = { render: () => <FramePreview /> };
export const Starting: Story = {
  render: () => <FramePreview initial="Starting" />,
};
export const Quiet: Story = { render: () => <FramePreview initial="Quiet" /> };
export const Waiting: Story = {
  render: () => <FramePreview initial="Waiting" />,
};
export const Ended: Story = { render: () => <FramePreview initial="Ended" /> };
export const Presence: Story = {
  render: () => <FramePreview initial="Dana, Elena here" />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <div className={styles.phoneStory}>
      <LivePhone />
    </div>
  ),
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => {
    const what =
      "Checking refunds for Müller GmbH against internationalcustomeroperations.example.com";
    return (
      <div className={styles.forms}>
        <TaskTray state="working" what={what} />
        <TaskTray
          state="working"
          what={what}
          variant="grid"
          presence={{ label: "Dana, Elena here", people: [] }}
        />
        <TaskTray
          state="working"
          what={what}
          variant="steps"
          steps={{ current: 99, total: 120 }}
        />
        <TaskTray
          state="working"
          what={what}
          variant="steps"
          steps={{ current: 0, total: 0 }}
        />
      </div>
    );
  },
};
