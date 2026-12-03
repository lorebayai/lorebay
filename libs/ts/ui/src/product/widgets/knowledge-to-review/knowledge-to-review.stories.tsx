import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { fn } from "storybook/test";
import {
  KnowledgeToReview,
  type KnowledgeToReviewProps,
} from "./knowledge-to-review";
import {
  storyKnowledgeToReviewInput,
  storyKnowledgeToReviewWorstCase,
} from "./knowledge-to-review.fixtures";
import styles from "./knowledge-to-review.module.css";

const meta = {
  title: "Product/Widgets/KnowledgeToReview",
  component: KnowledgeToReview,
  args: {
    ...storyKnowledgeToReviewInput,
    onOrderChange: fn(),
    onReview: fn(),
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
} satisfies Meta<typeof KnowledgeToReview>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Empty: Story = {
  args: { size: "S", batches: [], spaceFlags: [] },
};
export const Loading: Story = {
  args: { size: "S", batches: [], spaceFlags: [], state: { kind: "loading" } },
};

function RetryKnowledgeToReview(args: KnowledgeToReviewProps) {
  const [ready, setReady] = useState(false);
  return (
    <KnowledgeToReview
      {...args}
      batches={ready ? args.batches : []}
      spaceFlags={ready ? args.spaceFlags : []}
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
  render: (args) => <RetryKnowledgeToReview {...args} />,
};
export const WorstCase: Story = { args: storyKnowledgeToReviewWorstCase };
export const BySpace: Story = { args: { defaultOrder: "by-space" } };
export const MostProposals: Story = {
  args: { defaultOrder: "most-proposals" },
};
export const Viewer: Story = { args: { readOnly: true } };

function ScopedKnowledgeToReview(args: KnowledgeToReviewProps) {
  const [scoped, setScoped] = useState(true);
  return (
    <KnowledgeToReview
      {...args}
      scopeIds={scoped ? ["research"] : undefined}
      scope={
        scoped
          ? [
              {
                id: "research",
                label: "Customer research",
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
  render: (args) => <ScopedKnowledgeToReview {...args} />,
};
