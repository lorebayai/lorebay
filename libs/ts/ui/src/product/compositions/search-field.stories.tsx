import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  GoalSearch,
  ScopeSearch,
  internationalGoal,
  longGoal,
  longSpace,
  type SearchGoal,
  type SearchRecord,
} from "../../primitives/search-field/search-field.examples";
import styles from "../../primitives/search-field/search-field.stories.module.css";
import { GoalStatusProgress } from "../goals/goal-status";
import { StatusLabel } from "../shared/status-label";
import { PhoneStoryShell } from "../story-data/phone-story-shell";
import { goalChecks, space, world } from "../story-data/world";

const meta = {
  title: "Product/Compositions/SearchField",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;
const phoneGlobals = { viewport: { value: "phone", isRotated: false } };

const goals: readonly SearchGoal[] = world.goals
  .filter((goal) => goal.state !== "achieved")
  .map((goal) => ({
    id: `${goal.space}:${goal.key}`,
    title: goal.name,
    space: space(goal.space)?.name ?? goal.space,
    inOps: goal.space === "research",
    due: goal.due,
    state: goal.state,
    passed: goal.passed,
    says: goal.says,
    failed: goalChecks(goal).failed,
    total: goal.total,
  }));

const worstGoals = goals.map((goal) => ({
  ...goal,
  title:
    goal.title === "Crew launch"
      ? longGoal
      : goal.title === "Q4 customer stories"
        ? internationalGoal
        : goal.title,
  space: goal.inOps ? longSpace : goal.space,
}));

const spaceName = (id: string) => space(id)?.name ?? id;
const filesSpace = new Map([
  ["tidewater-invoice-oct.pdf", "ops"],
  ["Q4-forecast.xlsx", "ops"],
  ["crew-launch-preview.key", "crew"],
  ["pricing-sheet.csv", "crew"],
  ["refund-policy.md", "ops"],
  ["rowanfield-logo.png", "research"],
]);

const records: readonly SearchRecord[] = [
  ...world.goals.map((goal): SearchRecord => ({
    kind: "goal",
    title: goal.name,
    space: spaceName(goal.space),
    meta:
      goal.state === "achieved" ? `achieved ${goal.due}` : `due ${goal.due}`,
    texts: goal.checks.map(({ text }) => text),
  })),
  ...[
    ...world.tasks,
    ...world.olderTasks,
    {
      key: "T-55",
      title: "Refresh the vendor list",
      agent: "Scout",
      space: "ops",
      now: "Added 3 vendors",
    },
    {
      key: "T-56",
      title: "Check the partner list",
      agent: "Harbor",
      space: "research",
      now: "Confirmed all 14 partners",
    },
  ].map((task): SearchRecord => ({
    kind: "task",
    title: task.title,
    key: task.key,
    space: spaceName(task.space),
    meta: task.agent,
    texts: "now" in task ? [task.now] : undefined,
  })),
  ...world.knowledge.map((entry): SearchRecord => ({
    kind: "knowledge",
    title: entry.title,
    space: spaceName(entry.space),
    meta: `by ${entry.by}`,
  })),
  ...[
    ...world.files.map((file) => ({
      ...file,
      space: filesSpace.get(file.name) ?? "research",
    })),
    {
      name: "partner-list-signed.pdf",
      size: "96 KB",
      by: "Elena Ortiz",
      space: "research",
    },
    {
      name: "vendor-list-nov.csv",
      size: "14 KB",
      by: "Scout",
      space: "ops",
    },
    {
      name: "supplier-list.xlsx",
      size: "220 KB",
      by: "Dana Brooks",
      space: "ops",
    },
  ].map((file): SearchRecord => ({
    kind: "file",
    title: file.name,
    space: spaceName(file.space),
    meta: `${file.size} · ${file.by}`,
  })),
];

function GoalRow({ goal }: { goal: SearchGoal }) {
  return (
    <div className={styles.goal}>
      <div>
        {goal.title}
        <small>
          {goal.space} · due {goal.due}
        </small>
      </div>
      <StatusLabel object="goal" state={goal.state} />
      <div className={styles.progress}>
        <GoalStatusProgress checks={goal} />
      </div>
    </div>
  );
}

function Goals({
  initialQuery,
  phone,
  worst,
}: {
  initialQuery?: string;
  phone?: boolean;
  worst?: boolean;
}) {
  const list = (
    <GoalSearch
      goals={worst ? worstGoals : goals}
      renderGoal={(goal) => <GoalRow goal={goal} />}
      initialQuery={initialQuery}
      org={world.org.name}
      ops={spaceName("research")}
      phone={phone}
      worst={worst}
    />
  );
  return phone ? (
    <div className={styles.phoneShell}>
      <PhoneStoryShell space="research" section="Goals">
        {list}
      </PhoneStoryShell>
    </div>
  ) : (
    <main className={styles.stage}>{list}</main>
  );
}

export const ListHeader: Story = { render: () => <Goals /> };
export const Typing: Story = { render: () => <Goals initialQuery="p" /> };
export const NoMatch: Story = { render: () => <Goals initialQuery="zz" /> };
export const WorstCase: Story = { render: () => <Goals worst /> };
export const Scoped: Story = {
  render: () => (
    <main className={styles.stage}>
      <ScopeSearch records={records} />
    </main>
  ),
};
export const PhoneIdle: Story = {
  globals: phoneGlobals,
  render: () => <Goals phone />,
};
export const PhoneSearching: Story = {
  globals: phoneGlobals,
  render: () => <Goals phone initialQuery="p" />,
};
