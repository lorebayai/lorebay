import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { MyGoals, type MyGoalsProps } from "./my-goals";
import { storyGoals, storyManyGoals, storyViewerId } from "./my-goals.fixtures";
import styles from "./my-goals.module.css";

const meta = {
  title: "Product/Widgets/MyGoals",
  component: MyGoals,
  args: {
    goals: storyGoals,
    ownerId: storyViewerId,
    seeAll: { href: "/goals" },
  },
  decorators: [
    (Story, { args, parameters }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-width={parameters.width as string | undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof MyGoals>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };

export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = { args: { size: "S", goals: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};

function FailedGoals(args: MyGoalsProps) {
  const [loaded, setLoaded] = useState(false);
  return (
    <MyGoals
      {...args}
      state={
        loaded
          ? { kind: "ready" }
          : {
              kind: "failed",
              onRetry: () => {
                setLoaded(true);
              },
            }
      }
    />
  );
}

export const FailedThenRetry: Story = {
  args: { size: "S" },
  render: (args) => <FailedGoals {...args} />,
};

export const WorstCaseSmall: Story = {
  args: { size: "S", goals: storyManyGoals, ownerId: undefined },
};
export const WorstCaseMedium: Story = {
  args: { size: "M", goals: storyManyGoals, ownerId: undefined },
  parameters: { width: "case" },
};
export const WorstCaseLarge: Story = {
  args: { size: "L", goals: storyManyGoals, ownerId: undefined },
  parameters: { width: "case" },
};
export const WorstCasePhone: Story = {
  ...Phone,
  args: { size: "phone", goals: storyManyGoals, ownerId: undefined },
};

export const NearestDeadline: Story = {
  args: {
    size: "S",
    defaultOrder: "deadline",
    goals: storyManyGoals,
    ownerId: undefined,
  },
};

function ScopedGoals(args: MyGoalsProps) {
  const [scoped, setScoped] = useState(true);
  return (
    <MyGoals
      {...args}
      scope={
        scoped
          ? [
              {
                id: "research",
                label: "Customer research",
                onClear: () => {
                  setScoped(false);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  args: { size: "M", ownerId: undefined },
  render: (args) => <ScopedGoals {...args} />,
};

export const MenuDisabled: Story = {
  args: { size: "S", menu: { disabled: true } },
};
