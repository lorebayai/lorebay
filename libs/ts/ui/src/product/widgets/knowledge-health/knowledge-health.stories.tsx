import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import { WidgetFrame } from "../../../patterns/widget-frame";
import {
  KnowledgeHealth,
  KnowledgeOverviewSummary,
  type KnowledgeHealthProps,
} from "./knowledge-health";
import {
  noKnowledgeHealthFlags,
  storyKnowledgeHealthInput,
  storyKnowledgeHealthWorstCase,
} from "./knowledge-health.fixtures";
import styles from "./knowledge-health.stories.module.css";

export const OverviewSummary: Story = {
  render: () => (
    <WidgetFrame title="Knowledge health">
      <KnowledgeOverviewSummary
        entries={46}
        toFix={2}
        readTotal={868}
        reads={[53, 60, 62, 45, 70, 52, 66, 72, 69, 71, 50, 67, 65, 66].map(
          (value, index) => ({
            id: String(index),
            label: `Nov ${String(index + 12)}`,
            value,
          }),
        )}
      />
    </WidgetFrame>
  ),
};

export const OverviewSummaryOnPhone: Story = {
  ...OverviewSummary,
  globals: { viewport: { value: "phone", isRotated: false } },
};

const emptyData = {
  counts: noKnowledgeHealthFlags,
  driftCounts: undefined,
  folders: [],
  waits: undefined,
  oldest: undefined,
  entries: [],
} satisfies Partial<KnowledgeHealthProps>;

const meta = {
  title: "Product/Widgets/KnowledgeHealth",
  component: KnowledgeHealth,
  args: {
    ...storyKnowledgeHealthInput,
    onOrderChange: fn(),
    seeAll: { onClick: fn() },
  },
  decorators: [
    (Story, { args, id }) => (
      <div
        className={styles.story}
        data-size={args.size ?? "M"}
        data-wide={
          id.endsWith("--viewer") || id.endsWith("--worst-case") || undefined
        }
      >
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof KnowledgeHealth>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone", menu: { onAddToHome: fn() } },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Empty: Story = { args: { ...emptyData, size: "S" } };
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};
export const Loading: Story = {
  args: { ...emptyData, size: "S", state: { kind: "loading" } },
};

function RetryKnowledgeHealth(args: KnowledgeHealthProps) {
  const [ready, setReady] = useState(false);
  return (
    <KnowledgeHealth
      {...args}
      {...(ready ? {} : emptyData)}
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
  render: (args) => <RetryKnowledgeHealth {...args} />,
};
export const Viewer: Story = { args: { size: "M", viewer: true } };
export const WorstCase: Story = { args: storyKnowledgeHealthWorstCase };
export const Alphabetical: Story = { args: { defaultOrder: "alphabetical" } };

function ScopedKnowledgeHealth(args: KnowledgeHealthProps) {
  const [scoped, setScoped] = useState(true);
  return (
    <KnowledgeHealth
      {...args}
      {...(scoped && {
        ...emptyData,
        space: { id: "ops", name: "Ops & support" },
      })}
      scopeIds={scoped ? ["ops"] : undefined}
      scope={
        scoped
          ? [
              {
                id: "ops",
                label: "Ops & support",
                onClear: () => {
                  setScoped(false);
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
  render: (args) => <ScopedKnowledgeHealth {...args} />,
};
