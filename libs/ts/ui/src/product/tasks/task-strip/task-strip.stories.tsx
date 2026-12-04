import type { Meta, StoryObj } from "@storybook/react-vite";
import { Calendar, ListChecks, type LucideIcon } from "lucide-react";
import type { ReactNode } from "react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { FaceTab } from "../../requests/face-tab";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { storyTaskStatus } from "../../story-data/task-status";
import { agent, person, space, world } from "../../story-data/world";
import {
  TaskStatusBoard,
  TaskStrip,
  TaskStripList,
  TaskTimeline,
  type TaskStatusColumn,
  type TaskStripTask,
  type TaskTimelineItem,
} from "./task-strip";
import styles from "./task-strip-stories.module.css";

function fixture<T>(value: T | undefined): T {
  if (value === undefined)
    throw new Error(
      "A task strip needs the shared work and its Space or participant context.",
    );
  return value;
}

function task(
  taskKey: string,
  overrides: Partial<TaskStripTask> = {},
): TaskStripTask {
  const record = fixture(world.tasks.find(({ key }) => key === taskKey));
  const status = storyTaskStatus(record.state);
  if (status.object !== "task")
    throw new Error("The task strip example needs an execution state.");
  return {
    taskKey,
    title: record.title,
    state: status.state,
    now: record.now,
    age: record.age,
    ...overrides,
  };
}

const ops = fixture(space("research"));
const pricing = fixture(space("crew"));
const finance = fixture(space("ops"));
const harbor = fixture(agent("Harbor"));
const miles = fixture(person("Miles Carter"));
const elena = fixture(person("Elena Ortiz"));
const onboarding = fixture(
  world.goals.find(({ name }) => name === "Crew launch"),
);
const refundRequest = fixture(world.requests.find(({ id }) => id === "r2"));

const refund = task("T-41", {
  request: {
    question: refundRequest.q,
    age: refundRequest.age,
    who: elena.name,
    viewer: elena.name,
  },
});
const welcome = task("T-47");
const exceptionList: TaskStripTask = {
  taskKey: "T-52",
  title: "Cap exceptions list",
  state: "working",
  now: "Starting · reading cap-exceptions.md",
  age: "just now",
};
const calls = task("T-48", {
  now: "Which customers go first?",
  who: miles.name,
});
const nextRefunds: TaskStripTask = {
  taskKey: "T-50",
  title: "Refunds batch 4",
  state: "planned",
  now: `Planned by ${harbor.name} · starts Monday`,
};
const refundReport: TaskStripTask = {
  taskKey: "T-51",
  title: "November refund report",
  state: "blocked",
  who: nextRefunds.taskKey,
  now: `Planned by ${harbor.name}`,
};
const macros = task("T-46", {
  since: "6 h",
  now: "Drafted 12 support macros",
  age: "",
});
const mergedPricing = task("T-44", {
  output: {
    name: "pricing-sheet.csv",
    reviewState: "to-review",
    preview: {
      kind: "sheet",
      cols: "4",
      rows: "8",
      cells: [
        ["Rule", "Current", "Change", "New"],
        ["Bundle", "15%", "−5%", "10%"],
        ["Renewal", "8%", "+2%", "10%"],
        ["Partner", "10%", "—", "10%"],
      ],
    },
  },
});
const failedKit = task("T-29");
const oldExport: TaskStripTask = {
  taskKey: "T-43",
  title: "Old coupon export",
  state: "canceled",
  now: "Canceled by Priya · not needed",
  age: "2 d",
};
const longTask: TaskStripTask = {
  taskKey: "T-49",
  title:
    "Reconcile each vendor invoice from October against the bank export and flag all mismatches",
  state: "working",
  now: "Reconciliation helper for EMEA · 99+ left · Überweisung an Müller GmbH, $1,240,000.00",
  age: "4 h",
};

const taskStates = [
  refund,
  welcome,
  exceptionList,
  calls,
  nextRefunds,
  refundReport,
  macros,
  mergedPricing,
  failedKit,
  oldExport,
];
const weekDays = [
  "Tue 17",
  "Wed 18",
  "Thu 19",
  "Fri 20",
  "Sat 21",
  "Sun 22",
  "Mon 23",
];
const today = 4.55;
const plannedRefunds = {
  task: nextRefunds,
  start: 6,
  end: 7,
  figureAge: "Mon",
};
const week: readonly TaskTimelineItem[] = [
  { task: refund, start: 3, end: today },
  { task: calls, start: 3.3, end: today },
  { task: mergedPricing, start: 2, end: 4.38 },
  { task: failedKit, start: 1, end: 3.45 },
  { task: oldExport, start: 0.1, end: 1.5 },
  plannedRefunds,
  { task: { ...longTask, now: undefined }, start: 3.6, end: today },
];

const plan: readonly TaskTimelineItem[] = [
  { task: welcome, start: 3.5, end: today },
  { task: calls, start: 3.3, end: today },
  { task: failedKit, start: 1, end: 3.45 },
  plannedRefunds,
  { task: refundReport, start: 5.4, end: 6.4 },
];

const columns: readonly TaskStatusColumn[] = [
  { state: "planned", tasks: [nextRefunds, task("T-45")] },
  {
    state: "working",
    tasks: [
      {
        ...refund,
        waitingTab: (
          <FaceTab
            size="compact"
            state="waiting"
            who={elena.name}
            forViewer
            age={refundRequest.age}
          />
        ),
      },
      welcome,
    ],
  },
  { state: "done", tasks: [mergedPricing] },
  { state: "failed", tasks: [failedKit] },
];

function TaskTray({
  title,
  icon = ListChecks,
  children,
}: {
  title: string;
  icon?: LucideIcon;
  children: ReactNode;
}) {
  return (
    <Tray>
      <TrayHeader heading={<h2>{title}</h2>} icon={icon} />
      <Card>{children}</Card>
    </Tray>
  );
}

function Rows({ tasks }: { tasks: readonly TaskStripTask[] }) {
  return (
    <TaskStripList>
      {tasks.map((task) => (
        <TaskStrip key={task.taskKey} task={task} />
      ))}
    </TaskStripList>
  );
}

function NoTasks() {
  return (
    <TaskTray title={`Tasks · ${pricing.name}`}>
      <h3 className={styles.emptyTitle}>No tasks yet</h3>
      <p className={styles.emptyContent}>
        When an agent starts work here, it shows up as a row.
      </p>
    </TaskTray>
  );
}

const meta = {
  title: "Product/Tasks/TaskStrip",
  component: TaskStrip,
  parameters: { layout: "fullscreen" },
  decorators: [
    (Story, { parameters }) =>
      parameters.phoneShell ? (
        <Story />
      ) : (
        <main className={styles.stage}>
          <Story />
        </main>
      ),
  ],
} satisfies Meta<typeof TaskStrip>;

export default meta;
type Story = StoryObj;

export const ThisWeek: Story = {
  render: () => {
    const title = `${ops.name} and ${pricing.name} · this week`;
    return (
      <TaskTray icon={Calendar} title={title}>
        <TaskTimeline
          label={title}
          days={weekDays}
          today={today}
          items={week}
          legend
        />
      </TaskTray>
    );
  },
};

export const GoalPlan: Story = {
  render: () => {
    const title = `${onboarding.name} · plan`;
    return (
      <TaskTray title={title}>
        <TaskTimeline
          label={title}
          days={weekDays}
          today={today}
          items={plan}
        />
      </TaskTray>
    );
  },
};

export const WordRows: Story = {
  render: () => (
    <div className={styles.wordCases}>
      <TaskTray title="Tasks · every state">
        <Rows tasks={taskStates} />
      </TaskTray>
      <div className={styles.wordCasesSide}>
        <p>Worst case: a 90-character title</p>
        <TaskTray title={`Tasks · ${finance.name}`}>
          <Rows tasks={[longTask]} />
        </TaskTray>
        <p>Zero tasks</p>
        <NoTasks />
      </div>
    </div>
  ),
};

export const LongTitle: Story = {
  render: () => (
    <TaskTray title={`Tasks · ${finance.name}`}>
      <Rows tasks={[longTask]} />
    </TaskTray>
  ),
};

export const ZeroTasks: Story = { render: () => <NoTasks /> };

export const StatusColumns: Story = {
  render: () => <TaskStatusBoard label="Tasks by status" columns={columns} />,
};

export const Phone: Story = {
  parameters: { phoneShell: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Tasks">
      <Card
        className={styles.phone}
        size="tight"
        aria-label={`${ops.name} tasks`}
      >
        <Rows tasks={[refund, calls, nextRefunds, macros, failedKit]} />
      </Card>
    </PhoneStoryShell>
  ),
};
