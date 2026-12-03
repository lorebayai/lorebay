import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space, world } from "../../story-data/world";
import {
  storyDoneLatelyHidden,
  storyDoneLatelyHome,
  storyDoneLatelyOrdering,
  storyDoneLatelyWorstCase,
} from "./done-lately.fixtures";
import styles from "./done-lately.stories.module.css";
import { DoneLately, type DoneLatelyProps } from "./done-lately";

function DoneLatelyStory({ size = "M", ...args }: DoneLatelyProps) {
  return (
    <div className={styles.story} data-size={size}>
      <DoneLately {...args} size={size} />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/DoneLately",
  component: DoneLately,
  args: {
    ...storyDoneLatelyHome,
    menu: { remove: { label: "Remove from Home", onRemove: fn() } },
  },
  render: (args) => <DoneLatelyStory {...args} />,
} satisfies Meta<typeof DoneLately>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};
export const Loading: Story = {
  args: {
    size: "S",
    state: { kind: "loading" },
    weeks: [],
    goals: [],
    results: [],
  },
};

export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <PhoneStoryShell>
        <DoneLatelyStory {...args} />
      </PhoneStoryShell>
    </div>
  ),
};

export const Hidden: Story = {
  args: { ...storyDoneLatelyHidden, size: "S" },
  render: (args) => (
    <div className={styles.story} data-size={args.size}>
      <DoneLately {...args} />
      <p className={styles.hidden}>
        No goal of {world.me.first}&apos;s was achieved this week, so Done
        lately leaves Home until one is.
      </p>
    </div>
  ),
};

export const WorstCase: Story = {
  args: { ...storyDoneLatelyWorstCase, size: "M" },
  render: (args) => (
    <div className={styles.story} data-size="S">
      <DoneLately {...args} />
    </div>
  ),
};

function Retry(args: DoneLatelyProps) {
  const [status, setStatus] = useState<"failed" | "retrying" | "ready">(
    "failed",
  );
  useEffect(() => {
    if (status !== "retrying") return;
    const timer = window.setTimeout(() => {
      setStatus("ready");
    }, 700);
    return () => {
      window.clearTimeout(timer);
    };
  }, [status]);

  return (
    <DoneLatelyStory
      {...args}
      weeks={status === "ready" ? args.weeks : []}
      state={
        status === "ready"
          ? { kind: "ready" }
          : {
              kind: "failed",
              retrying: status === "retrying",
              onRetry: () => {
                setStatus("retrying");
              },
            }
      }
    />
  );
}

export const FailedThenRetry: Story = { args: { size: "S" }, render: Retry };

function SavedScope(args: DoneLatelyProps) {
  const [scopeIds, setScopeIds] = useState(args.scopeIds ?? []);
  const [size, setSize] = useState<WidgetFrameDesktopSize>("M");
  return (
    <DoneLatelyStory
      {...args}
      size={size}
      scopeIds={scopeIds}
      scope={scopeIds.map((id) => ({
        id,
        label: space(id)?.name ?? id,
        onClear: (cleared) => {
          setScopeIds((saved) => saved.filter((value) => value !== cleared));
        },
      }))}
      menu={{ ...args.menu, layout: { onResize: setSize } }}
    />
  );
}

export const Scoped: Story = {
  args: { ...storyDoneLatelyOrdering, scopeIds: ["research"] },
  render: SavedScope,
};

export const Ordered: Story = {
  args: { ...storyDoneLatelyOrdering, size: "L", onOrderChange: fn() },
};
