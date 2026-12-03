import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { Tag } from "../../../primitives/tag";
import {
  WaitingOnPeople,
  type WaitingOnPeopleProps,
} from "./waiting-on-people";
import {
  storyWaitingOnPeopleOverviewInput,
  storyWaitingOnPeopleWorstCase,
} from "./waiting-on-people.fixtures";
import styles from "./waiting-on-people.module.css";

const meta = {
  title: "Product/Widgets/WaitingOnPeople",
  component: WaitingOnPeople,
  args: {
    ...storyWaitingOnPeopleOverviewInput,
    onAnswer: fn(),
    onOpen: fn(),
    onOrderChange: fn(),
    seeAll: { onClick: fn() },
    menu: { onAddToHome: fn() },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-specimen={
          id.endsWith("--worst-case") || id.endsWith("--viewer")
            ? "wide"
            : undefined
        }
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof WaitingOnPeople>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Viewer: Story = { args: { audience: "viewer", menu: undefined } };
export const WorstCase: Story = {
  args: { ...storyWaitingOnPeopleWorstCase, space: undefined },
};
export const EmptySpace: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};

function RetryWaitingOnPeople(args: WaitingOnPeopleProps) {
  const [ready, setReady] = useState(false);
  return (
    <WaitingOnPeople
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
  render: (args) => <RetryWaitingOnPeople {...args} />,
};

function ScopedWaitingOnPeople(args: WaitingOnPeopleProps) {
  const [inOps, setInOps] = useState(true);
  return (
    <WaitingOnPeople
      {...args}
      scopeIds={inOps ? ["research"] : ["ops"]}
      headerActions={
        inOps ? undefined : <Tag variant="plain">Ops & support</Tag>
      }
      scope={
        inOps
          ? [
              {
                id: "research",
                label: "Customer research",
                onClear: () => {
                  setInOps(false);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  args: { space: undefined, headingLevel: 2 },
  render: (args) => <ScopedWaitingOnPeople {...args} />,
};
