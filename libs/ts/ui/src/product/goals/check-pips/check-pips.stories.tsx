import { englishTranslator } from "../../story-data/translator";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { Target } from "lucide-react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space, world } from "../../story-data/world";
import {
  CheckPip,
  CheckPips,
  CheckPipsBar,
  CheckPipsLegend,
  CheckPipsTrack,
  checkPipWords,
  type CheckPipItem,
  type CheckPipsProps,
} from "./check-pips";
import styles from "./check-pips-stories.module.css";

const meta = {
  title: "Product/Goals/CheckPips",
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

type Goal = {
  name: string;
  space: string;
  agent: string;
  checks: readonly CheckPipItem[];
  copy?: boolean;
};

const goals = world.goals.map((goal) => ({
  ...goal,
  space: space(goal.space)?.name ?? goal.space,
}));

function goalCheck(goalKey: string, checkKey: string): CheckPipItem {
  const check = world.goals
    .find(({ key }) => key === goalKey)
    ?.checks.find(({ key }) => key === checkKey);
  if (!check)
    throw new Error("The state examples need checks from the shared goals.");
  return check;
}

const payments = goals.find(({ key }) => key === "G-6");
if (!payments) throw new Error("The long check set needs a payment goal.");

const checks = goals.flatMap((goal) =>
  goal.checks.map((check) => ({
    ...check,
    key: `${goal.key} ${check.key}`,
  })),
);
const worstCase: Goal = {
  name: `${payments.name} · long check set`,
  space: payments.space,
  agent: payments.agent,
  copy: true,
  checks: [
    ...checks.filter(({ state }) => state === "passed").slice(0, 3),
    ...checks.filter(({ state }) => state === "says").slice(0, 2),
    ...checks.filter(({ state }) => state === "failed").slice(0, 1),
    ...checks.filter(({ state }) => state === "unchecked").slice(0, 6),
  ],
};

const allGoals = [...goals, worstCase];

const samples = [
  {
    check: goalCheck("G-6", "C-1"),
    explanation: "A person checked it, with a link or a note.",
  },
  {
    check: goalCheck("G-4", "C-2"),
    explanation: "The agent that did the work says so; no person has checked.",
  },
  {
    check: goalCheck("G-1", "C-1"),
    explanation: "A check failed; the goal reads Off track.",
  },
  {
    check: goalCheck("G-2", "C-3"),
    explanation: "Nobody has looked yet.",
  },
  {
    check: {
      ...goalCheck("G-6", "C-2"),
      state: "cleared",
      detail: "passed Nov 12 on version 2",
    },
    explanation: "The wording changed, so an earlier pass no longer counts.",
  },
  {
    check: {
      ...goalCheck("G-3", "C-3"),
      state: "frozen",
      detail: "the goal is achieved",
    },
    explanation: "The goal is achieved or dropped; its checks stop changing.",
  },
  {
    check: { ...goalCheck("G-6", "C-4"), state: "proposed" },
    explanation: "A change asks for this check; it is not in the goal yet.",
  },
] satisfies { check: CheckPipItem; explanation: string }[];

function GoalRows({
  items,
  variant,
}: {
  items: readonly Goal[];
  variant?: CheckPipsProps["variant"];
}) {
  return (
    <div>
      {items.map(({ name, space, agent, checks, copy }) => (
        <section className={styles.row} key={name}>
          <h4 className={styles.name}>{name}</h4>
          <p className={styles.space}>
            {copy && "Demo copy · "}
            {space}
          </p>
          <CheckPips
            name={name}
            checks={checks}
            agent={agent}
            variant={variant}
          />
        </section>
      ))}
    </div>
  );
}

export const EveryState: Story = {
  render: () => (
    <Card className={styles.states}>
      {samples.map(({ check, explanation }) => (
        <div className={styles.state} key={check.state}>
          <CheckPip state={check.state} aria-hidden="true" />
          <strong>{checkPipWords(englishTranslator, check)}</strong>
          <span>{explanation}</span>
        </div>
      ))}
    </Card>
  ),
};

export const SegmentedBar: Story = {
  render: () => (
    <Card className={styles.specimen}>
      <GoalRows items={allGoals} />
      <CheckPipsLegend />
    </Card>
  ),
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => (
    <PhoneStoryShell space="research" section="Goals">
      <Tray>
        <TrayHeader icon={Target} heading={<h3>Checks by goal</h3>} />
        <Card>
          <GoalRows
            items={goals.filter((goal) => goal.space === "Customer research")}
            variant="phone"
          />
        </Card>
      </Tray>
    </PhoneStoryShell>
  ),
};

export const WorstCase: Story = {
  render: () => (
    <Card className={styles.specimen}>
      <GoalRows items={[worstCase]} />
    </Card>
  ),
};

export const SegmentStates: Story = {
  render: () => (
    <Card className={styles.specimen}>
      <CheckPips
        name="Crew pricing page"
        checks={samples.map(({ check }, index) => ({
          ...check,
          key: `C-${String(index + 1)}`,
        }))}
      />
    </Card>
  ),
};

const pricingStates =
  goals
    .find(({ name }) => name === "Crew pricing page")
    ?.checks.map(({ state }) => state) ?? [];
const longTally: CheckPipItem["state"][] = Array.from(
  { length: 120 },
  (_, i) => (i < 41 ? "passed" : i < 96 ? "says" : "unchecked"),
);

export const Track: Story = {
  render: () => (
    <Card className={styles.specimen}>
      {[
        { name: "Crew pricing page", states: pricingStates },
        {
          name: "Dropped goal",
          states: pricingStates.map((state) =>
            state === "passed" ? ("frozen" as const) : state,
          ),
        },
        { name: "120 checks", states: longTally },
      ].map(({ name, states }) => (
        <div key={name} className={styles.row}>
          <p className={styles.name}>{name}</p>
          <CheckPipsTrack states={states} />
        </div>
      ))}
    </Card>
  ),
};

export const ResultTested: Story = {
  render: () => (
    <Card className={styles.specimen}>
      <div className={styles.row}>
        <p className={styles.name}>Tested · 1 of 3 checked</p>
        <CheckPipsTrack
          variant="task"
          states={["passed", "says", "unchecked"]}
        />
      </div>
      <div className={styles.row}>
        <p className={styles.name}>Tested · 13 of 40 checked</p>
        <CheckPipsTrack
          variant="task"
          states={longTally
            .slice(21, 61)
            .map((state, index) =>
              index >= 13 && state === "passed" ? "failed" : state,
            )}
        />
      </div>
    </Card>
  ),
};

const fortyOneChecks: CheckPipItem["state"][] = Array.from(
  { length: 41 },
  (_, index) =>
    index < 15
      ? "passed"
      : index < 21
        ? "says"
        : index < 24
          ? "failed"
          : "unchecked",
);

export const Bar: Story = {
  tags: ["rtl"],
  render: () => (
    <Card className={styles.specimen}>
      <div className={styles.row}>
        <p className={styles.name}>Mixed checks</p>
        <CheckPipsBar states={["passed", "says", "failed", "unchecked"]} />
      </div>
      <div className={styles.row}>
        <p className={styles.name}>Primary tone (task review)</p>
        <CheckPipsBar
          tone="primary"
          states={[
            "failed",
            "passed",
            "passed",
            "passed",
            "passed",
            "passed",
            "says",
            "unchecked",
            "unchecked",
          ]}
        />
      </div>
      <div className={styles.row}>
        <p className={styles.name}>No checks</p>
        <CheckPipsBar states={[]} />
      </div>
      <div className={styles.row}>
        <p className={styles.name}>One check</p>
        <CheckPipsBar states={["passed"]} />
      </div>
      <div className={styles.row}>
        <p className={styles.name}>41 checks (merged by state)</p>
        <CheckPipsBar states={fortyOneChecks} />
      </div>
      <div className={styles.row}>
        <p className={styles.name}>8 repeating periods</p>
        <CheckPipsBar
          unit="periods"
          states={[
            "passed",
            "passed",
            "passed",
            "failed",
            "passed",
            "passed",
            "passed",
            "unchecked",
          ]}
        />
      </div>
    </Card>
  ),
};
