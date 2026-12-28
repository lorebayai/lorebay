import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { world } from "../../story-data/world";
import {
  storyAgentSpendCorrection,
  storyAgentSpendInput,
  storyAgentSpendKnownIntervalOnly,
  storyAgentSpendKnownIntervals,
  storyAgentSpendNoDollars,
  storyAgentSpendOlderInterval,
  storyAgentSpendPartialInterval,
  storyAgentSpendStoppedTwoUnits,
  storyAgentSpendTwoUnits,
  storyAgentSpendWorstCase,
} from "./agent-spend.fixtures";
import styles from "./agent-spend.module.css";
import { AgentSpend, type AgentSpendProps } from "./agent-spend";

const meta = {
  title: "Product/Widgets/AgentSpend",
  component: AgentSpend,
  args: {
    ...storyAgentSpendInput,
    seeAll: { href: "/goals/spend" },
    onHowToStop: fn(),
    onHowToStopAgent: fn(),
  },
  decorators: [
    (Story, { args }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-worst={args.records === storyAgentSpendWorstCase || undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof AgentSpend>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const KnownIntervals: Story = {
  args: { size: "M", records: storyAgentSpendKnownIntervals },
};
export const KnownIntervalsSmall: Story = {
  args: { size: "S", records: storyAgentSpendKnownIntervals },
};
export const KnownIntervalsPhone: Story = {
  args: { size: "phone", records: storyAgentSpendKnownIntervals },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const KnownIntervalOnly: Story = {
  args: { size: "M", records: storyAgentSpendKnownIntervalOnly },
};
export const PartialInterval: Story = {
  args: { size: "M", records: storyAgentSpendPartialInterval },
};

export const Empty: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};

function FailedSpend(args: AgentSpendProps) {
  const [ready, setReady] = useState(false);
  return (
    <AgentSpend
      {...args}
      state={
        ready
          ? { kind: "ready" }
          : {
              kind: "failed",
              onRetry: () => {
                setReady(true);
              },
            }
      }
    />
  );
}

export const FailedThenRetry: Story = {
  args: { size: "S" },
  render: (args) => <FailedSpend {...args} />,
};

export const WorstCase: Story = {
  args: { size: "M", records: storyAgentSpendWorstCase },
};

function ScopedSpend(args: AgentSpendProps) {
  const [scoped, setScoped] = useState(true);
  const finance = world.spaces.find(({ id }) => id === "ops");
  const scope =
    scoped && finance
      ? [
          {
            id: finance.id,
            label: finance.name,
            onClear: () => {
              setScoped(false);
            },
          },
        ]
      : undefined;
  return (
    <AgentSpend {...args} scope={scope} scopeIds={scope?.map(({ id }) => id)} />
  );
}

export const Scoped: Story = {
  args: { size: "L" },
  render: (args) => <ScopedSpend {...args} />,
};

export const ScopedKnownIntervals: Story = {
  args: { size: "L", records: storyAgentSpendKnownIntervals },
  render: (args) => <ScopedSpend {...args} />,
};

export const MenuDisabled: Story = {
  args: { size: "S", menu: { disabled: true } },
};

const overviewOnly = {
  showLastReported: true,
  seeAll: undefined,
  onHowToStop: undefined,
  onHowToStopAgent: undefined,
};

export const TwoUnitsSmall: Story = {
  args: { size: "S", records: storyAgentSpendTwoUnits, ...overviewOnly },
};
export const TwoUnitsMedium: Story = {
  args: { size: "M", records: storyAgentSpendTwoUnits, ...overviewOnly },
};
export const TwoUnitsPhone: Story = {
  args: {
    size: "phone",
    records: storyAgentSpendTwoUnits,
    ...overviewOnly,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const NoDollarsSmall: Story = {
  args: { size: "S", records: storyAgentSpendNoDollars, ...overviewOnly },
};
export const NoDollarsMedium: Story = {
  args: { size: "M", records: storyAgentSpendNoDollars, ...overviewOnly },
};
export const NoDollarsPhone: Story = {
  args: {
    size: "phone",
    records: storyAgentSpendNoDollars,
    ...overviewOnly,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CorrectionBelowZero: Story = {
  args: {
    size: "M",
    records: storyAgentSpendCorrection,
    ...overviewOnly,
  },
};

export const StoppedTwoUnits: Story = {
  args: {
    size: "M",
    records: storyAgentSpendStoppedTwoUnits,
    ...overviewOnly,
  },
};

export const OlderInterval: Story = {
  args: {
    size: "M",
    records: storyAgentSpendOlderInterval,
    ...overviewOnly,
  },
};
