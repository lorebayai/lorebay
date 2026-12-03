import type { Meta, StoryObj } from "@storybook/react-vite";
import { Coins } from "lucide-react";
import { MeterGauge } from "../../primitives/meter";
import { MeterStoryFrame } from "../../primitives/meter/meter-story-frame";
import { StatusLabel, type StatusState } from "../shared/status-label";
import { space, world } from "../story-data/world";
import styles from "./meter-stories.module.css";

const meta = {
  title: "Product/Compositions/Meter",
  parameters: { layout: "centered" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

const wholeMoney = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
  minimumFractionDigits: 0,
  maximumFractionDigits: 0,
});
const preciseMoney = new Intl.NumberFormat("en-US", {
  style: "currency",
  currency: "USD",
});
const precise = (value: number) => preciseMoney.format(value);
const format = (value: number) =>
  Number.isInteger(value) ? wholeMoney.format(value) : precise(value);
const goalBudgetStatus = {
  on: "on track",
  risk: "at risk",
  off: "off track",
} satisfies Partial<Record<StatusState<"goal">, string>>;
const budgets = world.goals.flatMap(({ budget, name, state, space, due }) =>
  budget ? [{ budget, name, state, space, due }] : [],
);

interface GoalBudgetRow {
  name: string;
  state: keyof typeof goalBudgetStatus;
  space: string;
  due: string;
  budget: { used: number; cap: number };
}

function Budgets({ goals }: { goals: readonly GoalBudgetRow[] }) {
  return (
    <div className={styles.stage}>
      <MeterStoryFrame title="Goal budgets" icon={Coins}>
        <ul className={styles.rows}>
          {goals.map(({ name, budget, state, space: spaceId, due }) => {
            return (
              <li key={name} className={styles.row}>
                <p>
                  {name}
                  <small className={styles.detail}>
                    {space(spaceId)?.name} · due {due}
                  </small>
                </p>
                <MeterGauge
                  name={`${name} budget`}
                  value={budget.used}
                  max={budget.cap}
                  form="right"
                  labelWidth={12}
                  formatValue={precise}
                  formatLabel={format}
                  context={<StatusLabel object="goal" state={state} />}
                  valueText={`${precise(budget.used)} of ${precise(budget.cap)}, ${goalBudgetStatus[state]}`}
                />
              </li>
            );
          })}
        </ul>
      </MeterStoryFrame>
    </div>
  );
}

export const GoalBudgets: Story = {
  render: () => <Budgets goals={budgets} />,
};

export const WorstCase: Story = {
  render: () => (
    <Budgets
      goals={[
        {
          state: "off",
          space: "research",
          due: "Dec 12",
          name: "Crew launch for the EMEA reseller program, including the Überweisung an Müller GmbH",
          budget: { used: 1240000, cap: 1200000 },
        },
        {
          state: "risk",
          space: "crew",
          due: "Dec 10",
          name: "Q4 audit prep",
          budget: { used: 0, cap: 41.2 },
        },
      ]}
    />
  ),
};
