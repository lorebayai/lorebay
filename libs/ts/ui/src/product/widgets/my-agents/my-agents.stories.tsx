import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import {
  storyMyAgentsHome,
  storyMyAgentsWorstCase,
} from "./my-agents.fixtures";
import styles from "./my-agents.stories.module.css";
import { MyAgents, type MyAgentsProps } from "./my-agents";

function MyAgentsStory({ size = "M", ...args }: MyAgentsProps) {
  return (
    <div className={styles.story} data-size={size}>
      <MyAgents {...args} size={size} />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/MyAgents",
  component: MyAgents,
  args: {
    ...storyMyAgentsHome,
    onOpen: fn(),
    onAnswer: fn(),
    onReconnect: fn(),
    bringIn: { onClick: fn() },
    seeAll: { onClick: fn() },
    menu: { remove: { label: "Remove from Home", onRemove: fn() } },
  },
  render: (args) => <MyAgentsStory {...args} />,
} satisfies Meta<typeof MyAgents>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };

export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <PhoneStoryShell>
        <MyAgentsStory {...args} />
      </PhoneStoryShell>
    </div>
  ),
};

export const Empty: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", records: [], state: { kind: "loading" } },
};

function Retry(args: MyAgentsProps) {
  const [ready, setReady] = useState(false);
  return (
    <MyAgentsStory
      {...args}
      records={ready ? args.records : []}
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

export const FailedThenRetry: Story = { args: { size: "S" }, render: Retry };
export const WorstCase: Story = {
  args: { size: "L", records: storyMyAgentsWorstCase },
};
