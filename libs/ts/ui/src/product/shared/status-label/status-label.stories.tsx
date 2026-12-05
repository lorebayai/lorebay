import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks } from "lucide-react";
import { useState, type KeyboardEvent } from "react";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { VisuallyHidden } from "../../../primitives/visually-hidden";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { storyTaskStatus } from "../../story-data/task-status";
import { person, world } from "../../story-data/world";
import { StatusLabel, StatusLegend, type StatusLabelProps } from "./index";
import styles from "./status-label-stories.module.css";

const dana = person("dana")?.name;
const viewer = world.me.name;
const demo = { who: dana, since: "3 d", count: 2, viewer };
const worst = { who: "Müller GmbH", since: "99+ d", count: "99+", viewer };

const goalStates = [
  "on",
  "risk",
  "off",
  "missing",
  "blocked",
  "proposed",
  "achieved",
  "dropped",
  "new",
  "repeating",
  "over-budget",
] as const;
const agentStates = [
  "waiting-you",
  "working",
  "waiting",
  "blocked",
  "failed",
  "quiet",
  "idle",
] as const;
const requestStates = [
  "waiting",
  "answered",
  "approved",
  "declined",
  "withdrawn",
  "stale",
  "taken-back",
  "handed",
  "not-me",
] as const;
const reviewStates = [
  "to-review",
  "accepted",
  "returned",
  "declined",
  "delivered",
] as const;
const knowledgeStates = [
  "to-review",
  "current",
  "stale",
  "draft",
  "changed",
  "new-waiting",
] as const;
const objects = {
  Goal: {
    examples: goalStates.map((state) => ({ object: "goal" as const, state })),
  },
  Task: {
    examples: [
      { object: "task", state: "planned" },
      { object: "task", state: "working" },
      { object: "task", state: "waiting", who: viewer },
      { object: "task", state: "waiting" },
      { object: "task", state: "done" },
      { object: "task", state: "failed" },
      { object: "task", state: "canceled" },
      { object: "task", state: "quiet" },
      { object: "task", state: "blocked" },
    ],
    worst: [
      { object: "task", state: "waiting" },
      { object: "task", state: "quiet" },
      { object: "task", state: "blocked" },
    ],
  },
  Agent: {
    examples: agentStates.map((state) => ({ object: "agent" as const, state })),
    worst: [
      { object: "agent", state: "waiting" },
      { object: "agent", state: "blocked" },
      { object: "agent", state: "quiet" },
      { object: "agent", state: "idle" },
    ],
  },
  Request: {
    examples: [
      { object: "request", state: "waiting", who: viewer },
      ...requestStates.map((state) => ({ object: "request" as const, state })),
    ],
    worst: [
      { object: "request", state: "waiting" },
      { object: "request", state: "handed" },
    ],
  },
  Review: {
    examples: reviewStates.map((state) => ({
      object: "review" as const,
      state,
    })),
    worst: [{ object: "review", state: "delivered" }],
  },
  Verified: {
    examples: [
      { object: "verified", state: "checked" },
      { object: "verified", state: "claimed-pass" },
      { object: "verified", state: "failed" },
      { object: "verified", state: "not-run" },
    ],
  },
  Flag: {
    examples: [
      { object: "flag", state: "change" },
      { object: "flag", state: "broken" },
      { object: "flag", state: "review-passed" },
    ],
    worst: [
      { object: "flag", state: "broken" },
      { object: "flag", state: "review-passed" },
    ],
  },
} satisfies Record<
  string,
  { examples: StatusLabelProps[]; worst?: StatusLabelProps[] }
>;

type ObjectName = keyof typeof objects;
const objectNames = Object.keys(objects) as ObjectName[];

function StatusSet({
  labels,
  context = demo,
}: {
  labels: StatusLabelProps[];
  context?: typeof demo | typeof worst;
}) {
  return (
    <div className={styles.labels}>
      {labels.map((label) => (
        <StatusLabel
          key={`${label.object}-${label.state}-${label.who ?? ""}`}
          {...context}
          {...label}
        />
      ))}
    </div>
  );
}

function StatusSamples({ name }: { name: ObjectName }) {
  const labels = objects[name];
  return (
    <Card className={styles.samples}>
      <StatusSet labels={labels.examples} />
      {"worst" in labels && (
        <div className={styles.worst}>
          <p className={styles.caption}>Worst case</p>
          <StatusSet context={worst} labels={labels.worst} />
        </div>
      )}
    </Card>
  );
}

const legendData = {
  Goal: {
    note: `Goals in ${world.org.name}`,
    total: 6,
    counts: { on: 3, risk: 2, off: 1 },
  },
  Task: {
    note: `Tasks in ${world.org.name}`,
    total: 8,
    counts: {
      working: 2,
      waiting: 2,
      done: 1,
      failed: 1,
      planned: 1,
      quiet: 1,
    },
  },
  Agent: {
    note: `Agents in ${world.org.name}`,
    total: 4,
    counts: { working: 1, waiting: 1, idle: 1, quiet: 1 },
  },
  Request: {
    note: `Requests in ${world.org.name}`,
    total: 8,
    counts: { waiting: 8 },
  },
  Review: { note: "Reviews waiting", total: 2, counts: { "to-review": 2 } },
  Verified: {
    note: "Verified items in the result",
    total: 4,
    counts: { checked: 1, "claimed-pass": 1, failed: 1, "not-run": 1 },
  },
  Flag: { note: "Flags on Knowledge", total: 1, counts: { change: 1 } },
} satisfies Record<
  ObjectName,
  { note: string; total: number; counts: Record<string, number> }
>;

function selectBoundary(event: KeyboardEvent<HTMLElement>) {
  if (event.key !== "Home" && event.key !== "End") return;
  const items =
    event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="radio"]');
  const target = items[event.key === "Home" ? 0 : items.length - 1];
  if (!target) return;
  event.preventDefault();
  target.focus();
  target.click();
}

function PickedExamples({ legend = false }: { legend?: boolean }) {
  const [name, setName] = useState<ObjectName>("Goal");
  const [picked, setPicked] = useState<string | null>(null);
  const [announcement, setAnnouncement] = useState("");
  const { note, total, counts } = legendData[name];
  const stateCounts: Record<string, number> = counts;

  return (
    <div className={styles.picked}>
      <div className={styles.objectPicker}>
        <span className={styles.caption}>Object</span>
        <SegmentedControl
          aria-label="Object"
          className={styles.objectControl}
          value={name}
          onKeyDownCapture={selectBoundary}
          onValueChange={(value) => {
            if (value === null) return;
            setName(value as ObjectName);
            setPicked(null);
            setAnnouncement(`${value} words`);
          }}
        >
          {objectNames.map((object) => (
            <SegmentedControlItem
              className={styles.objectOption}
              value={object}
              key={object}
            >
              {object}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
      {legend ? (
        <Card className={styles.samples}>
          <StatusLegend
            key={name}
            label={`Filter by ${name.toLowerCase()} state`}
            items={objects[name].examples
              .filter((label) => !("who" in label))
              .map((label) => ({
                id: label.state,
                label: { ...demo, ...label },
                count: stateCounts[label.state] ?? 0,
              }))}
            total={{ label: note, count: total }}
            value={picked}
            onValueChange={setPicked}
          />
        </Card>
      ) : (
        <StatusSamples name={name} />
      )}
      <VisuallyHidden aria-live="polite">{announcement}</VisuallyHidden>
    </div>
  );
}

function TaskRows() {
  return (
    <Card className={styles.rowsCard}>
      <ul className={styles.rows}>
        {world.tasks.slice(0, 7).map((task) => (
          <li className={styles.row} key={task.key}>
            <div className={styles.task}>
              <strong>{task.title}</strong>
              <br />
              <span className={styles.meta}>
                {task.agent} · {task.now}
              </span>
            </div>
            <StatusLabel
              {...storyTaskStatus(task.state)}
              who={task.state === "Waiting" ? dana : undefined}
              viewer={viewer}
              since={task.age}
            />
          </li>
        ))}
        <li className={styles.row}>
          <strong className={styles.task}>Überweisung an Müller GmbH</strong>
          <StatusLabel object="task" state="quiet" since="99+ d" />
        </li>
        <li className={styles.row}>
          <strong className={styles.task}>請求書の確認</strong>
          <StatusLabel
            object="task"
            state="waiting"
            who={viewer}
            viewer={viewer}
          />
        </li>
      </ul>
    </Card>
  );
}

const meta = {
  title: "Product/Shared/StatusLabel",
  component: StatusLabel,
  tags: ["autodocs"],
  args: { object: "goal", state: "on" },
} satisfies Meta<typeof StatusLabel>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Picked: Story = { render: () => <PickedExamples /> };
export const FilterLegend: Story = { render: () => <PickedExamples legend /> };
export const Task: Story = { render: () => <StatusSamples name="Task" /> };
export const Agent: Story = { render: () => <StatusSamples name="Agent" /> };
export const Request: Story = {
  render: () => <StatusSamples name="Request" />,
};
export const Review: Story = { render: () => <StatusSamples name="Review" /> };
export const Verified: Story = {
  render: () => <StatusSamples name="Verified" />,
};
export const Flag: Story = { render: () => <StatusSamples name="Flag" /> };

export const OtherStates: Story = {
  render: () => (
    <Card className={styles.samples}>
      <p className={styles.caption}>File</p>
      <StatusSet
        labels={[
          { object: "file", state: "draft" },
          { object: "file", state: "current" },
          { object: "file", state: "cant-open" },
        ]}
      />
      <div className={styles.worst}>
        <p className={styles.caption}>Knowledge</p>
        <StatusSet
          labels={knowledgeStates.map((state) => ({
            object: "knowledge",
            state,
          }))}
        />
      </div>
      <div className={styles.worst}>
        <p className={styles.caption}>Person</p>
        <StatusSet labels={[{ object: "invitation", state: "pending" }]} />
      </div>
    </Card>
  ),
};

export const WorstCase: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <Card className={styles.samples}>
      <StatusSet
        context={worst}
        labels={[
          ...objects.Task.worst,
          ...objects.Request.worst,
          ...objects.Agent.worst,
          ...objects.Review.worst,
          ...objects.Flag.worst,
        ]}
      />
      <div className={styles.worst}>
        <StatusLabel object="flag" state="broken" count={1} />{" "}
        <StatusLabel
          object="request"
          state="handed"
          who="RechnungsprüfungsabteilungNordrheinWestfalen"
        />
      </div>
    </Card>
  ),
};

export const MissingDetails: Story = {
  render: () => (
    <Card className={styles.samples}>
      <div className={styles.labels}>
        <StatusLabel object="task" state="waiting" />
        <StatusLabel object="task" state="blocked" />
        <StatusLabel object="task" state="quiet" />
        <StatusLabel object="agent" state="idle" />
        <StatusLabel object="request" state="handed" />
        <StatusLabel object="review" state="delivered" />
        <StatusLabel object="flag" state="broken" />
        <StatusLabel object="flag" state="review-passed" />
      </div>
    </Card>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Tasks">
      <Tray className={styles.tasksTray}>
        <TrayHeader icon={ListChecks} heading={<h2>Tasks</h2>} />
        <TaskRows />
      </Tray>
    </PhoneStoryShell>
  ),
};
