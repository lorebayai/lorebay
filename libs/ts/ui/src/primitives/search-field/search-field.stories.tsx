import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  GoalSearch,
  ScopeSearch,
  internationalGoal,
  longGoal,
  longSpace,
  type SearchGoal,
  type SearchRecord,
} from "./search-field.examples";
import { SearchField } from "./search-field";
import styles from "./search-field.stories.module.css";

const meta = {
  title: "Primitives/SearchField",
  component: SearchField,
  tags: ["autodocs"],
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj;
const phoneGlobals = { viewport: { value: "phone", isRotated: false } };

const goals: readonly SearchGoal[] = [
  {
    id: "partner",
    title: "Crew launch",
    space: "Customer research",
    inOps: true,
    due: "Dec 12",
    state: "off",
    passed: 1,
    says: 1,
    failed: 1,
    total: 4,
  },
  {
    id: "vendor",
    title: "Vendor payments",
    space: "Ops & support",
    inOps: false,
    due: "Dec 5",
    state: "risk",
    passed: 2,
    says: 0,
    failed: 0,
    total: 5,
  },
  {
    id: "crew",
    title: "Crew pricing page",
    space: "Crew launch",
    inOps: false,
    due: "Dec 10",
    state: "risk",
    passed: 1,
    says: 1,
    failed: 0,
    total: 3,
  },
  {
    id: "support",
    title: "Q4 customer stories",
    space: "Customer research",
    inOps: true,
    due: "Nov 27",
    state: "on",
    passed: 3,
    says: 0,
    failed: 0,
    total: 4,
  },
  {
    id: "hiring",
    title: "Customer interview round",
    space: "Customer research",
    inOps: true,
    due: "Nov 30",
    state: "on",
    passed: 4,
    says: 0,
    failed: 0,
    total: 5,
  },
  {
    id: "docs",
    title: "Crew launch webinar",
    space: "Crew launch",
    inOps: false,
    due: "Dec 1",
    state: "on",
    passed: 2,
    says: 1,
    failed: 0,
    total: 3,
  },
];

const states = { on: "On track", off: "Off track", risk: "At risk" };

function StandInGoal({ goal }: { goal: SearchGoal }) {
  return (
    <div className={styles.goal}>
      <div>
        {goal.title}
        <small>
          {goal.space} · due {goal.due}
        </small>
      </div>
      <span className={styles.goalState}>{states[goal.state]}</span>
      <span className={styles.progress}>
        <span className={styles.track} aria-hidden="true">
          <span
            style={{ width: `${String((goal.passed / goal.total) * 100)}%` }}
          />
          <span
            style={{ width: `${String((goal.says / goal.total) * 100)}%` }}
          />
        </span>
        {goal.passed} of {goal.total}
      </span>
    </div>
  );
}

const records: readonly SearchRecord[] = [
  {
    kind: "goal",
    title: "Crew launch",
    space: "Customer research",
    meta: "due Dec 12",
    texts: ["Partner list signed off"],
  },
  {
    kind: "goal",
    title: "Vendor payments",
    space: "Ops & support",
    meta: "due Dec 5",
    texts: ["Vendor list is current"],
  },
  {
    kind: "task",
    key: "T-45",
    title: "Supplier list",
    space: "Ops & support",
    meta: "Scout",
    texts: ["Starts Monday"],
  },
  {
    kind: "task",
    key: "T-55",
    title: "Refresh the vendor list",
    space: "Ops & support",
    meta: "Scout",
    texts: ["Added 3 vendors"],
  },
  {
    kind: "task",
    key: "T-56",
    title: "Check the partner list",
    space: "Customer research",
    meta: "Harbor",
    texts: ["Confirmed all 14 partners"],
  },
  {
    kind: "knowledge",
    title: "Vendor list",
    space: "Ops & support",
    meta: "by Dana Brooks",
  },
  {
    kind: "file",
    title: "partner-list-signed.pdf",
    space: "Customer research",
    meta: "96 KB · Elena Ortiz",
  },
  {
    kind: "file",
    title: "vendor-list-nov.csv",
    space: "Ops & support",
    meta: "14 KB · Scout",
  },
  {
    kind: "file",
    title: "supplier-list.xlsx",
    space: "Ops & support",
    meta: "220 KB · Dana Brooks",
  },
];
const worstGoals = goals.map((goal) => ({
  ...goal,
  title:
    goal.id === "partner"
      ? longGoal
      : goal.id === "hiring"
        ? internationalGoal
        : goal.title,
  space: goal.inOps ? longSpace : goal.space,
}));

function ListExample({
  initialQuery,
  worst,
  phone,
  disabled,
}: {
  initialQuery?: string;
  worst?: boolean;
  phone?: boolean;
  disabled?: boolean;
}) {
  const content = (
    <GoalSearch
      goals={worst ? worstGoals : goals}
      renderGoal={(goal) => <StandInGoal goal={goal} />}
      initialQuery={initialQuery}
      worst={worst}
      phone={phone}
      disabled={disabled}
    />
  );
  return <main className={phone ? styles.phone : styles.stage}>{content}</main>;
}

export const ListHeader: Story = { render: () => <ListExample /> };
export const Typing: Story = { render: () => <ListExample initialQuery="p" /> };
export const NoMatch: Story = {
  render: () => <ListExample initialQuery="zz" />,
};
export const WorstCase: Story = { render: () => <ListExample worst /> };
export const Disabled: Story = { render: () => <ListExample disabled /> };
export const Scoped: Story = {
  render: () => (
    <main className={styles.stage}>
      <ScopeSearch records={records} />
    </main>
  ),
};
export const ScopedEmpty: Story = {
  render: () => (
    <main className={styles.stage}>
      <ScopeSearch records={records} initialKind="task" initialQuery="zz" />
    </main>
  ),
};
export const ScopedIdle: Story = {
  render: () => (
    <main className={styles.stage}>
      <ScopeSearch records={records} initialQuery="" />
    </main>
  ),
};
export const PhoneIdle: Story = {
  globals: phoneGlobals,
  render: () => <ListExample phone />,
};
export const PhoneSearching: Story = {
  globals: phoneGlobals,
  render: () => <ListExample phone initialQuery="p" />,
};
