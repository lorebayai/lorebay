import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { Tag } from "../../../primitives/tag";
import { AskedByYou, type AskedByYouProps } from "./asked-by-you";
import {
  storyAskedByYouInput,
  storyAskedByYouWorstCase,
} from "./asked-by-you.fixtures";
import styles from "./asked-by-you.module.css";

const meta = {
  title: "Product/Widgets/AskedByYou",
  component: AskedByYou,
  args: {
    ...storyAskedByYouInput,
    onOrderChange: fn(),
    seeAll: { onClick: fn() },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-specimen={id.endsWith("--worst-case") ? "wide" : undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof AskedByYou>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const ByPerson: Story = { args: { size: "M", defaultOrder: "person" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const WorstCase: Story = { args: storyAskedByYouWorstCase };
export const Empty: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};

function RetryAskedByYou(args: AskedByYouProps) {
  const [ready, setReady] = useState(false);
  return (
    <AskedByYou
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
  render: (args) => <RetryAskedByYou {...args} />,
};

function ScopedAskedByYou(args: AskedByYouProps) {
  const [inOps, setInOps] = useState(true);
  return (
    <AskedByYou
      {...args}
      scopeIds={inOps ? ["research"] : ["crew"]}
      headerActions={inOps ? undefined : <Tag variant="plain">Crew launch</Tag>}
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
  args: { headingLevel: 2 },
  render: (args) => <ScopedAskedByYou {...args} />,
};
