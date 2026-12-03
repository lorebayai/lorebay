import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { space } from "../../story-data/world";
import {
  storyReturnedAndFailedInput,
  storyReturnedAndFailedWorstCase,
} from "./returned-and-failed.fixtures";
import styles from "./returned-and-failed.module.css";
import {
  ReturnedAndFailed,
  type ReturnedAndFailedProps,
} from "./returned-and-failed";

const meta = {
  title: "Product/Widgets/ReturnedAndFailed",
  component: ReturnedAndFailed,
  args: {
    ...storyReturnedAndFailedInput,
    scopeIds: ["research"],
    menu: { onAddToHome: fn() },
    seeAll: { href: "/tasks" },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-worst={id.endsWith("--worst-case") || undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof ReturnedAndFailed>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const PairedKinds: Story = {
  args: { size: "M", scopeIds: ["crew"] },
};
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Empty: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};

function RetryReturnedAndFailed(args: ReturnedAndFailedProps) {
  const [ready, setReady] = useState(false);
  return (
    <ReturnedAndFailed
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
  render: (args) => <RetryReturnedAndFailed {...args} />,
};

export const WorstCase: Story = {
  args: {
    size: "L",
    scopeIds: [],
    records: storyReturnedAndFailedWorstCase,
  },
};

function ScopedReturnedAndFailed(args: ReturnedAndFailedProps) {
  const [scoped, setScoped] = useState(true);
  const pricing = space("crew");
  const scope =
    scoped && pricing
      ? [
          {
            id: pricing.id,
            label: pricing.name,
            onClear: () => {
              setScoped(false);
            },
          },
        ]
      : undefined;
  return (
    <ReturnedAndFailed
      {...args}
      scope={scope}
      scopeIds={scope?.map(({ id }) => id)}
    />
  );
}

export const Scoped: Story = {
  args: { size: "M" },
  render: (args) => <ScopedReturnedAndFailed {...args} />,
};

export const MenuDisabled: Story = {
  args: { size: "S", menu: { disabled: true } },
};
