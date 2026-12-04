import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Tag } from "../../../primitives/tag";
import { Deadlines, type DeadlinesProps } from "./deadlines";
import {
  storyDeadlinesInput,
  storyDeadlinesWorstCase,
} from "./deadlines.fixtures";
import styles from "./deadlines.module.css";

const meta = {
  title: "Product/Widgets/Deadlines",
  component: Deadlines,
  args: {
    ...storyDeadlinesInput,
    seeAll: { href: "/spaces/research/goals?view=timeline" },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-specimen={
          id.endsWith("--finance") || id.endsWith("--worst-case")
            ? "case"
            : undefined
        }
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof Deadlines>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Finance: Story = {
  args: {
    size: "L",
    scopeIds: ["ops"],
    seeAll: { href: "/spaces/ops/goals?view=timeline" },
  },
};
export const WorstCase: Story = {
  args: { size: "M", records: storyDeadlinesWorstCase, scopeIds: undefined },
};
export const Empty: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};
export const Stale: Story = { args: { state: { kind: "stale", age: "2 h" } } };

function RetryDeadlines(args: DeadlinesProps) {
  const [ready, setReady] = useState(false);
  return (
    <Deadlines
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
  render: (args) => <RetryDeadlines {...args} />,
};

function ScopedDeadlines(args: DeadlinesProps) {
  const [size, setSize] = useState<"S" | "M" | "L">("L");
  const [editable, setEditable] = useState(true);
  return (
    <Deadlines
      {...args}
      size={size}
      scopeIds={editable ? ["ops"] : ["research"]}
      scope={
        editable
          ? [
              {
                id: "ops",
                label: "Ops & support",
                onClear: () => {
                  setEditable(false);
                },
              },
            ]
          : undefined
      }
      headerActions={
        editable ? undefined : <Tag variant="plain">Customer research</Tag>
      }
      seeAll={{
        href: `/spaces/${editable ? "ops" : "research"}/goals?view=timeline`,
      }}
      menu={{ layout: { onResize: setSize }, disabled: args.menu?.disabled }}
    />
  );
}

export const Scoped: Story = {
  args: { size: "L" },
  render: (args) => <ScopedDeadlines {...args} />,
};
export const MenuDisabled: Story = {
  ...Scoped,
  args: { size: "L", menu: { disabled: true } },
};
