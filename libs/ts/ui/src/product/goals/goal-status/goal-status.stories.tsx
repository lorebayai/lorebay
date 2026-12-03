import type { Meta, StoryObj } from "@storybook/react-vite";
import { Target } from "lucide-react";
import { useId, useState, type ReactNode } from "react";
import { Card } from "../../../primitives/card";
import {
  SegmentedControl,
  SegmentedControlItem,
} from "../../../primitives/segmented-control";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { goalChecks, space, world } from "../../story-data/world";
import {
  GoalStatus,
  GoalStatusBand,
  GoalStatusRollup,
  GoalStatusWords,
  type GoalStatusBandProps,
  type GoalStatusRollupItem,
} from "./goal-status";
import styles from "./goal-status-stories.module.css";

type Goal = GoalStatusBandProps["goal"];

const goals: Goal[] = world.goals.map((goal) => ({
  key: goal.key,
  name: goal.name,
  state: goal.state,
  due: goal.due,
  space: space(goal.space)?.name,
  checks: {
    passed: goal.passed,
    says: goal.says,
    failed: goalChecks(goal).failed,
    total: goal.total,
  },
  budget: goal.budget,
  reason: goal.name === "Crew launch" ? "C-1 failed · Nov 20" : goal.reason,
  update: goal.update,
}));

const [
  partnerOnboarding,
  vendorPayments,
  pricingCleanup,
  supportReplies,
  hiringPipeline,
  docsRefresh,
] = goals as [Goal, Goal, Goal, Goal, Goal, Goal];

function copy(goal: Goal, changes: Partial<Goal>): Goal {
  return { ...goal, ...changes, copy: true };
}

const proposed = copy(hiringPipeline, {
  state: "proposed",
  due: "Dec 4",
  checks: { kind: "proposed", passed: 0, failed: 0, total: 6 },
  note: "Proposed by Tide · waiting for Elena",
});
const newGoal = copy(docsRefresh, {
  state: "new",
  checks: { passed: 0, failed: 0, total: 3 },
  note: "New · first update due Nov 23",
});
const missing = copy(vendorPayments, {
  state: "missing",
  reason: undefined,
  update: "Update missing · due Nov 20 from Scout",
});
const blocked = copy(hiringPipeline, {
  state: "blocked",
  waitingOnYou: true,
});
const achieved = copy(hiringPipeline, {
  note: "Achieved Nov 19 · confirmed by Elena",
});
const dropped = copy(docsRefresh, {
  state: "dropped",
  note: "Dropped · 2 of 3 checked when it stopped",
});
const late = copy(supportReplies, {
  state: "off",
  due: "Nov 18",
  late: "3 d past deadline",
});
const recurring = copy(supportReplies, {
  checks: { kind: "recurring", passed: 7, failed: 0, total: 8 },
  note: "Repeats weekly · held 7 of 8 weeks",
});
const over = copy(pricingCleanup, {
  budget: { used: 230, cap: 200 },
  reason: "$30 over budget",
});
const unreported = copy(vendorPayments, {
  state: "on",
  checks: { passed: 0, failed: 0, total: 5 },
  budget: { used: null, cap: 400 },
  reason: undefined,
  update: undefined,
});

const copies = [
  {
    goal: proposed,
    detail: (
      <>
        waiting for Elena · <span className={styles.count}>6</span> checks
      </>
    ),
  },
  {
    goal: newGoal,
    detail: (
      <>
        first update due Nov 23 · <span className={styles.count}>0 of 3</span>{" "}
        checked
      </>
    ),
  },
  { goal: missing, detail: "due Nov 20 from Scout" },
  { goal: blocked, detail: `waiting on you · due ${blocked.due}` },
  { goal: achieved, detail: "Nov 12 · confirmed by Elena" },
  { goal: dropped },
  { goal: late },
  { goal: recurring },
];

const bands = [
  { label: "At risk", goal: vendorPayments, time: 0.6 },
  { label: "Off track", goal: partnerOnboarding, time: 0.475 },
  { label: "On track", goal: supportReplies, time: 0.8 },
  { label: "No budget", goal: docsRefresh, time: 0.5 },
  { label: "Over budget", goal: over, time: 0.45 },
  { label: "Nothing reported", goal: unreported, time: 0.1 },
  { label: "Proposed", goal: proposed, time: 0.85 },
  { label: "Blocked", goal: blocked, time: 0.85 },
  { label: "Achieved", goal: achieved, time: 0.8 },
];
const today = world.today.slice(4);

function GoalsTray({
  heading,
  children,
}: {
  heading: string;
  children: ReactNode;
}) {
  return (
    <Tray>
      <TrayHeader icon={Target} heading={<h3>{heading}</h3>} />
      <Card>{children}</Card>
    </Tray>
  );
}

function TodayControl({
  on,
  onChange,
}: {
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  const id = useId();
  return (
    <div className={styles.tickControl}>
      <span className={styles.controlLabel} id={id}>
        Spend's today tick
      </span>
      <SegmentedControl
        className={styles.controlOptions}
        aria-labelledby={id}
        value={on ? "on" : "off"}
        onValueChange={(value) => {
          onChange(value === "on");
        }}
      >
        <SegmentedControlItem value="off">Off</SegmentedControlItem>
        <SegmentedControlItem value="on">On</SegmentedControlItem>
      </SegmentedControl>
    </div>
  );
}

function GoalRows() {
  return (
    <div className={styles.specimen}>
      <GoalsTray heading="Goals in Rowanfield">
        <div>
          {goals.map((goal) => (
            <GoalStatus key={goal.name} goal={goal} />
          ))}
        </div>
      </GoalsTray>
      <GoalsTray heading="Demo copies: states Rowanfield has no goal in yet">
        <div>
          {copies.map(({ goal }) => (
            <GoalStatus key={`${goal.name}-${goal.state}`} goal={goal} />
          ))}
        </div>
      </GoalsTray>
    </div>
  );
}

function GoalBands() {
  const [selected, setSelected] = useState("At risk");
  const [showTick, setShowTick] = useState(false);
  const band = bands.find(({ label }) => label === selected);
  const id = useId();
  return (
    <div className={styles.specimen}>
      <TodayControl on={showTick} onChange={setShowTick} />
      <div className={styles.stateControl}>
        <span className={styles.controlLabel} id={id}>
          State
        </span>
        <SegmentedControl
          className={styles.controlOptions}
          aria-labelledby={id}
          value={selected}
          onValueChange={(value) => {
            if (value !== null) setSelected(value);
          }}
        >
          {bands.map(({ label }) => (
            <SegmentedControlItem key={label} value={label}>
              {label}
            </SegmentedControlItem>
          ))}
        </SegmentedControl>
      </div>
      {band && (
        <Card>
          <GoalStatusBand
            goal={band.goal}
            today={showTick ? { fraction: band.time, date: today } : undefined}
          />
        </Card>
      )}
      <p className={styles.status} role="status">
        {band?.label} band. Spend's today tick {showTick ? "on" : "off"}.
      </p>
    </div>
  );
}

function rollup(
  name: string,
  rows: readonly Goal[],
  summary?: boolean,
): GoalStatusRollupItem {
  return {
    name,
    summary,
    counts: {
      off: rows.filter(({ state }) => state === "off").length,
      risk: rows.filter(({ state }) => state === "risk").length,
      on: rows.filter(({ state }) => state === "on").length,
    },
  };
}

const rollups = [
  rollup(world.org.name, goals, true),
  ...world.spaces.map(({ name }) =>
    rollup(
      name,
      goals.filter((goal) => goal.space === name),
    ),
  ),
  rollup("Support (new space)", []),
];

const meta = {
  title: "Product/Goals/GoalStatus",
} satisfies Meta;
export default meta;
type Story = StoryObj<typeof meta>;

export const Row: Story = { render: () => <GoalRows /> };

export const StatusBand: Story = { render: () => <GoalBands /> };

export const BandStates: Story = {
  render: () => (
    <div className={styles.bandCases}>
      {bands.map(({ label, goal }) => (
        <div className={styles.specimen} key={label}>
          <h3 className={styles.controlLabel}>{label}</h3>
          <Card>
            <GoalStatusBand goal={goal} />
          </Card>
        </div>
      ))}
    </div>
  ),
};

export const TodayTick: Story = {
  render: () => (
    <div className={styles.specimen}>
      <Card>
        <GoalStatusBand
          goal={vendorPayments}
          today={{ fraction: 0.6, date: today }}
        />
      </Card>
      <Card>
        <GoalStatusBand goal={over} today={{ fraction: 0.45, date: today }} />
      </Card>
    </div>
  ),
};

export const PlainWords: Story = {
  render: () => (
    <div className={styles.specimen}>
      <Card>
        <div>
          {goals.map((goal) => (
            <GoalStatusWords key={goal.name} goal={goal} />
          ))}
        </div>
      </Card>
      <GoalsTray heading="Demo copies">
        <div>
          {copies.map(({ goal, detail }) => (
            <GoalStatusWords
              key={`${goal.name}-${goal.state}`}
              goal={goal}
              detail={detail}
            />
          ))}
        </div>
      </GoalsTray>
    </div>
  ),
};

export const SpaceRollup: Story = {
  render: () => (
    <div className={styles.specimen}>
      <Card>
        <GoalStatusRollup items={rollups} />
      </Card>
      <p className={styles.controlLabel}>
        The last row is a demo space with no goals.
      </p>
    </div>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Goals">
      <Tray>
        <TrayHeader icon={Target} heading={<h3>Goals</h3>} />
        <Card className={styles.phoneCard}>
          <div>
            {[
              ...goals.filter((goal) => goal.space === "Customer research"),
              proposed,
              achieved,
            ].map((goal) => (
              <GoalStatus key={`${goal.name}-${goal.state}`} goal={goal} />
            ))}
          </div>
        </Card>
      </Tray>
    </PhoneStoryShell>
  ),
};

export const VendorPaymentsOnPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell
      tab="Spaces"
      push={{ back: "Goals", title: "Vendor payments" }}
    >
      <Tray>
        <Card className={styles.phoneCard}>
          <GoalStatusBand goal={vendorPayments} />
        </Card>
      </Tray>
    </PhoneStoryShell>
  ),
};

const longGoal: Goal = {
  ...vendorPayments,
  name: "Reconcile the October and November international vendor invoices before the quarter closes",
  space: "Finanzdienstleistungen für Müller GmbH",
  checks: { passed: 41, says: 58, failed: 0, total: 120 },
  budget: { used: 23_005_000, cap: 2_000_000 },
};

export const WorstCase: Story = {
  render: () => (
    <div className={styles.specimen}>
      <GoalsTray heading="Goals in Rowanfield">
        <div>
          <GoalStatus goal={longGoal} />
          <GoalStatus
            goal={{
              ...docsRefresh,
              name: "Überweisung an Müller GmbH",
              checks: { passed: 0, failed: 0, total: 0 },
            }}
          />
          <GoalStatus
            goal={{
              ...supportReplies,
              name: "Έλεγχος τιμολογίων",
              checks: { passed: 1, failed: 0, total: 1 },
            }}
          />
        </div>
      </GoalsTray>
      <Card>
        <GoalStatusBand goal={longGoal} />
      </Card>
    </div>
  ),
};
