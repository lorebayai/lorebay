import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { Tag } from "../../../primitives/tag";
import { space } from "../../story-data/world";
import { WaitingOnYou, type WaitingOnYouProps } from "./waiting-on-you";
import {
  storyWaitingOnYouInput,
  storyWaitingOnYouWorstCase,
} from "./waiting-on-you.fixtures";
import styles from "./waiting-on-you.module.css";

const meta = {
  title: "Product/Widgets/WaitingOnYou",
  component: WaitingOnYou,
  args: { ...storyWaitingOnYouInput, onAnswer: fn(), onOpen: fn() },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-specimen={id.endsWith("--worst-case") ? "worst-case" : undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof WaitingOnYou>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCase: Story = { args: storyWaitingOnYouWorstCase };
export const Empty: Story = { args: { size: "S", records: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};

function RetryWaitingOnYou(args: WaitingOnYouProps) {
  const [ready, setReady] = useState(false);
  return (
    <WaitingOnYou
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
  render: (args) => <RetryWaitingOnYou {...args} />,
};

const ops = space("ops");
const crew = space("crew");
if (!ops || !crew) throw new Error("The scope picker needs two sample spaces.");
const scopes = { ops, crew };

function ScopedWaitingOnYou(args: WaitingOnYouProps) {
  const [editable, setEditable] = useState(true);
  const selected = editable ? scopes.ops : scopes.crew;
  return (
    <WaitingOnYou
      {...args}
      scopeIds={[selected.id]}
      headerActions={
        editable ? undefined : <Tag variant="plain">{selected.name}</Tag>
      }
      scope={
        editable
          ? [
              {
                id: selected.id,
                label: selected.name,
                onClear: () => {
                  setEditable(false);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  render: (args) => <ScopedWaitingOnYou {...args} />,
};
