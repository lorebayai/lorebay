import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { Tag } from "../../../primitives/tag";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import {
  storyCantOpenInOps,
  storyCantOpenInput,
  storyCantOpenWorstCase,
} from "./cant-open.fixtures";
import { CantOpen, type CantOpenProps } from "./cant-open";
import styles from "./cant-open.stories.module.css";

function WidgetStory({
  example,
  ...props
}: CantOpenProps & { example?: "worst-case" }) {
  const [chosenSize, setChosenSize] = useState<WidgetFrameDesktopSize>();
  const size = chosenSize ?? props.size ?? "M";
  return (
    <div className={styles.story} data-size={size} data-example={example}>
      <CantOpen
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
  title: "Product/Widgets/CantOpen",
  component: CantOpen,
  args: { ...storyCantOpenInOps, menu: { onAddToHome: fn() } },
  render: (args) => <WidgetStory {...args} />,
} satisfies Meta<typeof CantOpen>;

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
export const Empty: Story = {
  args: { size: "S", spaceId: undefined, scopeIds: ["archive"] },
};
export const Loading: Story = {
  args: { size: "S", links: [], state: { kind: "loading" } },
};

function Retry({ links, ...args }: CantOpenProps) {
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
      links={attempt === "ready" ? links : []}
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
  args: { size: "M", links: storyCantOpenWorstCase },
  render: (args) => <WidgetStory {...args} example="worst-case" />,
};

function ScopedWidget(args: CantOpenProps) {
  const [includeOps, setIncludeOps] = useState(true);
  return (
    <WidgetStory
      {...args}
      scopeIds={includeOps ? ["research", "crew"] : ["crew"]}
      headerActions={<Tag variant="plain">Crew launch</Tag>}
      scope={
        includeOps
          ? [
              {
                id: "research",
                label: "Customer research",
                onClear: () => {
                  setIncludeOps(false);
                },
              },
            ]
          : undefined
      }
    />
  );
}

export const Scoped: Story = {
  args: {
    ...storyCantOpenInput,
    spaceId: undefined,
    size: "M",
    headingLevel: 2,
    menu: {},
  },
  render: (args) => <ScopedWidget {...args} />,
};
