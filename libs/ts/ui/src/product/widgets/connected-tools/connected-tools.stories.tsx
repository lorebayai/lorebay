import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { cx } from "../../../styles/cx";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { ConnectedTools, type ConnectedToolsProps } from "./connected-tools";
import {
  storyConnectedToolsHome,
  storyConnectedToolsWorstCase,
} from "./connected-tools.fixtures";
import styles from "./connected-tools.stories.module.css";

function ConnectedToolsStory({
  size = "M",
  wide,
  ...args
}: ConnectedToolsProps & { wide?: boolean }) {
  return (
    <div className={cx(styles.story, wide && styles.wide)} data-size={size}>
      <ConnectedTools {...args} size={size} />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/ConnectedTools",
  component: ConnectedTools,
  args: {
    ...storyConnectedToolsHome,
    onReconnect: fn(async () => {
      await new Promise((resolve) => window.setTimeout(resolve, 1_200));
      return {
        status: { state: "live", label: "In use now" },
        lastUsed: "now",
      } as const;
    }),
    onDisconnect: fn(),
    seeAll: { onClick: fn() },
    menu: { remove: { label: "Remove from Home", onRemove: fn() } },
  },
  render: (args) => <ConnectedToolsStory {...args} />,
} satisfies Meta<typeof ConnectedTools>;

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
        <ConnectedToolsStory {...args} />
      </PhoneStoryShell>
    </div>
  ),
};
export const Empty: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", records: [], state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};
export const Viewer: Story = {
  args: { size: "M", viewer: true },
  render: (args) => <ConnectedToolsStory {...args} wide />,
};
export const WorstCase: Story = {
  args: { size: "M", records: storyConnectedToolsWorstCase },
  render: (args) => <ConnectedToolsStory {...args} wide />,
};

function Retry(args: ConnectedToolsProps) {
  const [ready, setReady] = useState(false);
  return (
    <ConnectedToolsStory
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
