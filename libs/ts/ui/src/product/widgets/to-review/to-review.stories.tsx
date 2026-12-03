import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { Tag } from "../../../primitives/tag";
import { ToReview, type ToReviewProps } from "./to-review";
import {
  storyToReviewInOps,
  storyToReviewInput,
  storyToReviewWorstCase,
} from "./to-review.fixtures";
import styles from "./to-review.stories.module.css";

function WidgetStory({
  example,
  ...props
}: ToReviewProps & { example?: string }) {
  const [chosenSize, setChosenSize] = useState<WidgetFrameDesktopSize>();
  const size = chosenSize ?? props.size ?? "M";

  return (
    <div className={styles.story} data-size={size} data-example={example}>
      <ToReview
        {...props}
        size={size}
        menu={props.menu ?? { layout: { onResize: setChosenSize } }}
      />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/ToReview",
  component: ToReview,
  args: { ...storyToReviewInput, onReview: fn() },
  render: (args) => <WidgetStory {...args} />,
} satisfies Meta<typeof ToReview>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Empty: Story = { args: { size: "S", scopeIds: ["archive"] } };
export const Loading: Story = {
  args: { size: "S", results: [], state: { kind: "loading" } },
};

function Retry({ results, ...args }: ToReviewProps) {
  const [state, setState] = useState<"failed" | "retrying" | "ready">("failed");
  useEffect(() => {
    if (state !== "retrying") return;
    const timer = window.setTimeout(() => {
      setState("ready");
    }, 700);
    return () => {
      window.clearTimeout(timer);
    };
  }, [state]);

  return (
    <WidgetStory
      {...args}
      results={state === "ready" ? results : []}
      state={
        state === "ready"
          ? { kind: "ready" }
          : {
              kind: "failed",
              retrying: state === "retrying",
              onRetry: () => {
                setState("retrying");
              },
            }
      }
    />
  );
}

export const FailedThenRetry: Story = {
  args: { size: "S" },
  render: (args) => <Retry {...args} />,
};
export const InSpace: Story = {
  args: { size: "S", ...storyToReviewInOps },
};
export const WorstCase: Story = {
  args: { size: "M", results: storyToReviewWorstCase },
  render: (args) => <WidgetStory {...args} example="worst-case" />,
};

function ScopedWidget(args: ToReviewProps) {
  const [editableScope, setEditableScope] = useState(true);
  return (
    <WidgetStory
      {...args}
      scopeIds={editableScope ? ["research", "crew"] : ["crew"]}
      headerActions={<Tag variant="plain">Crew launch</Tag>}
      scope={
        editableScope
          ? [
              {
                id: "research",
                label: "Customer research",
                onClear: () => {
                  setEditableScope(false);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  args: { size: "M", headingLevel: 2 },
  render: (args) => <ScopedWidget {...args} />,
};
