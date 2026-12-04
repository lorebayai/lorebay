import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { Pinned, type PinnedProps } from "./pinned";
import { storyPinnedInput, storyPinnedWorstCase } from "./pinned.fixtures";
import styles from "./pinned.module.css";

const meta = {
  title: "Product/Widgets/Pinned",
  component: Pinned,
  args: {
    ...storyPinnedInput,
    seeAll: { href: "/spaces/research/pins" },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-specimen={
          id.endsWith("--home") || id.endsWith("--worst-case")
            ? "case"
            : undefined
        }
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof Pinned>;

export default meta;
type Story = StoryObj<typeof meta>;

function EditablePinned(args: PinnedProps) {
  const [removed, setRemoved] = useState<readonly string[]>([]);

  return (
    <Pinned
      {...args}
      pins={args.pins.filter(({ id }) => !removed.includes(id))}
      onUnpin={(pin) => {
        setRemoved((current) => [...current, pin.id]);
        return () => {
          setRemoved((current) => current.filter((id) => id !== pin.id));
        };
      }}
    />
  );
}

export const Small: Story = {
  args: { size: "S" },
  render: (args) => <EditablePinned {...args} />,
};
export const Medium: Story = {
  args: { size: "M" },
  render: (args) => <EditablePinned {...args} />,
};
export const Large: Story = {
  args: { size: "L" },
  render: (args) => <EditablePinned {...args} />,
};
export const Phone: Story = {
  args: { size: "phone" },
  render: (args) => <EditablePinned {...args} />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = { args: { size: "S" } };
export const Home: Story = {
  args: { context: { page: "home" }, seeAll: { href: "/home/pins" } },
};
export const Files: Story = {
  args: { context: { page: "space", spaceId: "research", view: "files" } },
  render: (args) => <EditablePinned {...args} />,
};
export const WorstCase: Story = {
  args: { pins: storyPinnedWorstCase },
  render: (args) => <EditablePinned {...args} />,
};

export const Empty: Story = { args: { size: "S", pins: [] } };
export const EmptyOnHome: Story = {
  args: { size: "S", pins: [], context: { page: "home" } },
};
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};

function RetryPinned(args: PinnedProps) {
  const [ready, setReady] = useState(false);
  return (
    <EditablePinned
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
  render: (args) => <RetryPinned {...args} />,
};
