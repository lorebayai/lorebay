import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { Tag } from "../../../primitives/tag";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import {
  storyEvidenceForChecksCovered,
  storyEvidenceForChecksInOps,
  storyEvidenceForChecksWorstCase,
} from "./evidence-for-checks.fixtures";
import {
  EvidenceForChecks,
  type EvidenceForChecksProps,
} from "./evidence-for-checks";
import styles from "./evidence-for-checks.stories.module.css";

function WidgetStory({
  example,
  ...props
}: EvidenceForChecksProps & { example?: "worst-case" }) {
  const [chosenSize, setChosenSize] = useState<WidgetFrameDesktopSize>();
  const size = chosenSize ?? props.size ?? "M";
  return (
    <div className={styles.story} data-size={size} data-example={example}>
      <EvidenceForChecks
        {...props}
        size={size}
        menu={{
          ...props.menu,
          layout: { onResize: setChosenSize, ...props.menu?.layout },
        }}
      />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/EvidenceForChecks",
  component: EvidenceForChecks,
  args: storyEvidenceForChecksInOps,
  render: (args) => <WidgetStory {...args} />,
} satisfies Meta<typeof EvidenceForChecks>;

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
      <PhoneStoryShell space="research">
        <WidgetStory {...args} />
      </PhoneStoryShell>
    </div>
  ),
};
export const NoChecks: Story = {
  args: { size: "S", goals: [] },
};
export const EveryCheckCovered: Story = {
  args: {
    size: "S",
    ...storyEvidenceForChecksCovered,
  },
};
export const Loading: Story = {
  args: { size: "S", goals: [], state: { kind: "loading" } },
};

function Retry({ goals, ...args }: EvidenceForChecksProps) {
  const [attempt, setAttempt] = useState<"failed" | "retrying" | "ready">(
    "failed",
  );
  useEffect(() => {
    if (attempt !== "retrying") return;
    const timer = window.setTimeout(() => {
      setAttempt("ready");
    }, 700);
    return () => {
      window.clearTimeout(timer);
    };
  }, [attempt]);

  return (
    <WidgetStory
      {...args}
      goals={attempt === "ready" ? goals : []}
      state={
        attempt === "ready"
          ? { kind: "ready" }
          : {
              kind: "failed",
              retrying: attempt === "retrying",
              onRetry: () => {
                setAttempt("retrying");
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
export const WorstCase: Story = {
  args: { size: "M", ...storyEvidenceForChecksWorstCase },
  render: (args) => <WidgetStory {...args} example="worst-case" />,
};

function ScopedWidget(props: EvidenceForChecksProps) {
  const [scopeIds, setScopeIds] = useState(["research", "crew"]);
  return (
    <WidgetStory
      {...props}
      spaceId={undefined}
      scopeIds={scopeIds}
      headerActions={<Tag variant="plain">Crew launch</Tag>}
      scope={
        scopeIds.includes("research")
          ? [
              {
                id: "research",
                label: "Customer research",
                onClear: () => {
                  setScopeIds(["crew"]);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  args: { spaceId: undefined, size: "M", headingLevel: 2 },
  render: (args) => <ScopedWidget {...args} />,
};
