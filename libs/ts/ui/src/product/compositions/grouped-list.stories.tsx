import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  ChevronDown,
  House,
  Inbox,
  Layers,
  ListChecks,
  Newspaper,
  Search,
  UserRound,
  Wrench,
} from "lucide-react";
import { Fragment, type ReactNode } from "react";
import { Icon } from "../../icon";
import { EmptyState } from "../../patterns/empty-state";
import {
  GroupedList,
  type GroupedListGroup,
} from "../../patterns/grouped-list";
import { Badge } from "../../primitives/badge";
import { Card } from "../../primitives/card";
import { Skeleton } from "../../primitives/skeleton";
import { Tile } from "../../primitives/tile";
import { Tray, TrayHeader } from "../../primitives/tray";
import { AgentMark } from "../shared/agent-mark";
import { SamplePromptAction, SampleRows } from "../shared/sample-rows";
import { StatusLabel } from "../shared/status-label";
import { agent, person, space, world } from "../story-data/world";
import styles from "../../patterns/grouped-list/grouped-list-composition.module.css";

type Task = Omit<(typeof world.tasks)[number], "state"> & {
  state: (typeof world.tasks)[number]["state"] | "Returned";
};

const stateGroups = [
  { id: "waiting", title: "Waiting on people", states: ["Waiting"] },
  { id: "attention", title: "Failed or quiet", states: ["Failed", "Quiet"] },
  { id: "returned", title: "Returned", states: ["Returned"] },
  { id: "working", title: "Working", states: ["Working"] },
  { id: "planned", title: "Planned", states: ["Planned"], defaultOpen: false },
  {
    id: "done",
    title: "Done · last 7 days",
    states: ["Done"],
    defaultOpen: false,
  },
];

const tasks: readonly Task[] = [
  ...world.tasks.filter((task) => task.space === "research"),
  {
    key: "T-49",
    title: "Refunds batch 4",
    agent: "Harbor",
    space: "research",
    state: "Planned",
    now: "Starts after T-41",
    age: "",
  },
  {
    key: "T-50",
    title: "Partner FAQ",
    agent: "Tide",
    space: "research",
    state: "Done",
    now: "Answered 12 questions",
    age: "1 d",
  },
  {
    key: "T-51",
    title: "Refund email macros",
    agent: "Harbor",
    space: "research",
    state: "Returned",
    now: "Miles returned v1: check answer 9 against the cap",
    age: "5 h",
  },
];

const worstAgent: Readonly<Record<string, string>> = {
  "T-47": "Invoice-reconciliation-eu-west",
  "T-48": "Quill",
  "T-49": "Scout",
};

const worstTasks: readonly Task[] = [
  ...tasks.map((task) => ({
    ...task,
    agent: worstAgent[task.key] ?? task.agent,
  })),
  ...Array.from({ length: 12 }, (_, i): Task => ({
    key: `T-${String(55 + i)}`,
    title:
      i === 0
        ? "Reconcile October refunds for Tidewater Print and three partner accounts in the EU"
        : `Partner follow-up ${String(i)}`,
    agent: i % 3 === 2 ? "Tide" : "Harbor",
    space: "research",
    state: "Working",
    age: `${String((i + 1) * 9)} min`,
    now: i === 0 ? "Matched 41 of 96 orders" : "Reading the partner thread",
  })),
];

const ageUnits = { min: 1, h: 60, d: 1440 } as const;
const tones = { 1: "tint-1", 2: "tint-2", 3: "tint-3" } as const;

function ageInMinutes(task: Task) {
  const match = /^(\d+) (min|h|d)$/u.exec(task.age);
  return match
    ? Number(match[1]) * ageUnits[match[2] as keyof typeof ageUnits]
    : -1;
}

function TaskAgent({ name }: { name: string }) {
  const entry = agent(name);
  return <AgentMark name={name} tone={entry && tones[entry.tint]} nested />;
}

function TaskRow({ task }: { task: Task }) {
  const { key, title, state, age, now } = task;
  const who = state === "Waiting" ? person("miles")?.name : undefined;
  const details = now.replace(/^(Waiting on Miles: |Quiet for 6 h$)/u, "");
  const description = details.charAt(0).toUpperCase() + details.slice(1);
  return (
    <div className={styles.task}>
      <span className={styles.state}>
        {state === "Returned" ? (
          <StatusLabel object="review" state="returned" />
        ) : state === "To review" || state === "Delivered" ? (
          <StatusLabel
            object="review"
            state={state === "To review" ? "to-review" : "delivered"}
          />
        ) : (
          <StatusLabel
            object="task"
            state={state.toLowerCase() as Lowercase<typeof state>}
            who={who}
            viewer={world.me.name}
            since={age}
          />
        )}
      </span>
      <span className={styles.taskMain}>
        <span className={styles.title}>
          <span className={styles.taskKey}>{key}</span>
          {title}
        </span>
        <span className={styles.details}>
          <TaskAgent name={task.agent} />
          {description && <span aria-hidden="true"> · </span>}
          {description}
        </span>
      </span>
      <span className={styles.age}>{age}</span>
    </div>
  );
}

function completionRank({ state }: Task) {
  return state === "Done" ? 2 : state === "Planned" ? 1 : 0;
}

function groupTasks(source: readonly Task[]): GroupedListGroup[] {
  const sorted = source.toSorted(
    (a, b) =>
      completionRank(a) - completionRank(b) ||
      ageInMinutes(b) - ageInMinutes(a) ||
      Number(a.key.slice(2)) - Number(b.key.slice(2)),
  );
  return stateGroups.map(({ id, title, states, defaultOpen }) => {
    const matches = sorted.filter((task) => states.includes(task.state));
    const summary =
      id === "planned"
        ? matches.map((task) => `${task.agent} 1`).join(" · ")
        : id === "done"
          ? `Show ${String(matches.length)}`
          : undefined;
    return {
      id,
      title,
      defaultOpen,
      collapsedSummary: summary,
      rows: matches.map((task) => <TaskRow key={task.key} task={task} />),
    };
  });
}

const columns = (
  <div className={styles.columnLabels}>
    <span>State</span>
    <span>Task</span>
    <span>Age</span>
  </div>
);

function LoadingRows({ phone }: { phone: boolean }) {
  return (
    <div role="status" aria-label="Loading tasks" className={styles.loading}>
      <Skeleton className={styles.loadingHeading} />
      {(phone
        ? [
            ["58%", "46%"],
            ["42%", "60%"],
          ]
        : [
            ["58%", "46%"],
            ["42%", "60%"],
            ["70%", "38%"],
          ]
      ).map(([title, detail], index) => (
        <Fragment key={title}>
          {index === 2 && <Skeleton className={styles.loadingHeading} />}
          <div className={styles.placeholder}>
            <Skeleton className={styles.loadingChip} />
            <div className={styles.placeholderMain}>
              <Skeleton
                className={styles.loadingTitle}
                style={{ width: title }}
              />
              <Skeleton style={{ width: detail }} />
            </div>
            <Skeleton className={styles.loadingAge} />
          </div>
        </Fragment>
      ))}
    </div>
  );
}

const sections = ["Overview", "Goals", "Tasks", "Knowledge", "Files", "Feed"];
const phoneTabs = [
  { name: "Home", icon: House },
  { name: "Inbox", icon: Inbox },
  { name: "Feed", icon: Newspaper },
  { name: "Spaces", icon: Layers },
  { name: "Me", icon: UserRound },
];

function PhoneTasks({ children }: { children: ReactNode }) {
  const ops = space("research");
  return (
    <div className={styles.phoneFrame}>
      <div className={styles.phoneHeader} aria-hidden="true">
        <Tile icon={Wrench} size="phone" tone={ops && tones[ops.tint]} />
        <div className={styles.phoneName}>
          <strong>
            {ops?.name} <Icon icon={ChevronDown} />
          </strong>
          <span>{world.org.name}</span>
        </div>
        <Icon icon={Search} className={styles.phoneSearch} />
      </div>
      <div className={styles.sections} aria-hidden="true">
        {sections.map((name) => (
          <span key={name} data-current={name === "Tasks"}>
            {name}
          </span>
        ))}
      </div>
      <main className={styles.phone}>
        <h1>Tasks</h1>
        {children}
      </main>
      <div className={styles.phoneTabs} aria-hidden="true">
        {phoneTabs.map(({ name, icon }) => (
          <span key={name} data-current={name === "Spaces"}>
            <Icon icon={icon} />
            {name}
            {name === "Inbox" && (
              <Badge count={3} size="sm" placement="phone" />
            )}
          </span>
        ))}
      </div>
    </div>
  );
}

function TasksExample({
  worst = false,
  phone = false,
  state = "ready",
}: {
  worst?: boolean;
  phone?: boolean;
  state?: "ready" | "empty" | "loading";
}) {
  const list =
    state === "empty" ? (
      <EmptyState
        className={styles.empty}
        title={null}
        description="Agents add tasks as they work."
        sample={<SampleRows />}
        action={
          phone ? undefined : (
            <SamplePromptAction prompt="List the current tasks in Ops and summarize what needs my attention." />
          )
        }
      />
    ) : state === "loading" ? (
      <LoadingRows phone={phone} />
    ) : (
      <GroupedList
        groups={groupTasks(worst ? worstTasks : tasks)}
        columns={columns}
        headingLevel={2}
      />
    );

  return phone ? (
    <PhoneTasks>{list}</PhoneTasks>
  ) : (
    <main className={styles.stage}>
      <Tray>
        <TrayHeader icon={ListChecks} heading={<h1>Tasks</h1>} />
        <Card size="tight" className={styles.card}>
          {list}
        </Card>
      </Tray>
    </main>
  );
}

const meta = {
  title: "Product/Compositions/GroupedList",
  component: TasksExample,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof TasksExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const StateGroups: Story = {};
export const WorstCase: Story = { args: { worst: true } };
export const Empty: Story = { args: { state: "empty" } };
export const Loading: Story = { args: { state: "loading" } };
export const Phone: Story = {
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const PhoneEmpty: Story = {
  ...Phone,
  args: { phone: true, state: "empty" },
};
export const PhoneLoading: Story = {
  ...Phone,
  args: { phone: true, state: "loading" },
};
export const PhoneWorstCase: Story = {
  ...Phone,
  args: { phone: true, worst: true },
};
