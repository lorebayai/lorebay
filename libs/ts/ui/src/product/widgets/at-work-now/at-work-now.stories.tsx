import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { Tag } from "../../../primitives/tag";
import { world } from "../../story-data/world";
import {
  storyAtWorkNowIdle,
  storyAtWorkNowInput,
  storyAtWorkNowJoin,
  storyAtWorkNowWorstCase,
} from "./at-work-now.fixtures";
import styles from "./at-work-now.module.css";
import { AtWorkNow, type AtWorkNowProps } from "./at-work-now";

const meta = {
  title: "Product/Widgets/AtWorkNow",
  component: AtWorkNow,
  args: {
    ...storyAtWorkNowInput,
    scopeIds: ["research"],
    seeAll: { onClick: fn() },
    onOpen: fn(),
    menu: { onAddToHome: fn() },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-specimen={
          /--(first-join|idle)$/.test(id)
            ? "small"
            : /--worst-case$/.test(id)
              ? "wide"
              : undefined
        }
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof AtWorkNow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const FirstJoin: Story = {
  args: { records: [], presence: storyAtWorkNowJoin },
};
export const Idle: Story = {
  args: { records: [], presence: storyAtWorkNowIdle },
};
export const Empty: Story = { args: { size: "S", records: [] } };
export const MoreThanShown: Story = { args: { size: "M", atLeast: true } };
export const ByGoal: Story = { args: { defaultOrder: "goal" } };
export const WorstCase: Story = {
  args: {
    records: storyAtWorkNowWorstCase,
    scopeIds: storyAtWorkNowWorstCase.map(({ space }) => space.id),
  },
};
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};
export const MenuDisabled: Story = {
  args: { size: "S", menu: { disabled: true } },
};

function FailedWork(args: AtWorkNowProps) {
  const [failed, setFailed] = useState(true);
  return (
    <AtWorkNow
      {...args}
      state={
        failed
          ? {
              kind: "failed",
              onRetry: () => {
                setFailed(false);
              },
            }
          : { kind: "ready" }
      }
    />
  );
}

export const FailedThenRetry: Story = {
  args: { size: "S" },
  render: (args) => <FailedWork {...args} />,
};

const ops = world.spaces.find(({ id }) => id === "research");
const finance = world.spaces.find(({ id }) => id === "ops");

function ScopedWork(args: AtWorkNowProps) {
  const [selected, setSelected] = useState(true);
  return (
    <AtWorkNow
      {...args}
      scopeIds={selected ? ["ops"] : ["research"]}
      headerActions={
        ops && !selected ? <Tag variant="plain">{ops.name}</Tag> : undefined
      }
      scope={
        finance && selected
          ? [
              {
                id: finance.id,
                label: finance.name,
                onClear: () => {
                  setSelected(false);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  args: { size: "M" },
  render: (args) => <ScopedWork {...args} />,
};
