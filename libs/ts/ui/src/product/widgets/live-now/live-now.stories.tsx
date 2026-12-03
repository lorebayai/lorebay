import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { Tag } from "../../../primitives/tag";
import { space } from "../../story-data/world";
import { storyLiveNowInput, storyLiveNowWorstCase } from "./live-now.fixtures";
import styles from "./live-now.module.css";
import { LiveNow, type LiveNowProps } from "./live-now";

const now = Date.now();
const input = storyLiveNowInput(now);
const worstCase = storyLiveNowWorstCase(now);

const meta = {
  title: "Product/Widgets/LiveNow",
  component: LiveNow,
  args: {
    ...input,
    onOpen: fn(),
    menu: { onAddToHome: fn() },
    seeAll: { href: "/tasks?view=list" },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-specimen={id.endsWith("--viewer") ? "viewer" : undefined}
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof LiveNow>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Viewer: Story = {
  args: {
    items: input.items.map((item) =>
      item.request
        ? { ...item, request: { ...item.request, canOpen: false } }
        : item,
    ),
  },
};

export const WorstCase: Story = { args: { size: "L", items: worstCase } };
export const Empty: Story = { args: { size: "S", items: [] } };
export const Loading: Story = {
  args: { size: "S", state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};
export const MenuDisabled: Story = {
  args: { size: "S", menu: { disabled: true } },
};

function RetryLiveNow(args: LiveNowProps) {
  const [ready, setReady] = useState(false);
  return (
    <LiveNow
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
  render: (args) => <RetryLiveNow {...args} />,
};

const ops = space("ops");
const crew = space("crew");
if (!ops || !crew) throw new Error("The scope picker needs two sample spaces.");
const scopes = { ops, crew };

function ScopedLiveNow(args: LiveNowProps) {
  const [editable, setEditable] = useState(true);
  const selected = editable ? scopes.ops : scopes.crew;
  return (
    <LiveNow
      {...args}
      scopeIds={[selected.id]}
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
      headerActions={
        editable ? undefined : <Tag variant="plain">{selected.name}</Tag>
      }
    />
  );
}

export const Scoped: Story = {
  args: {
    items: [
      ...input.items,
      ...worstCase.filter(
        ({ spaceId }) => spaceId === ops.id || spaceId === crew.id,
      ),
    ],
  },
  render: (args) => <ScopedLiveNow {...args} />,
};
