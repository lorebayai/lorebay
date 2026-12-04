import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space } from "../../story-data/world";
import {
  storyThisWeekBoundaries,
  storyThisWeekGallery,
  storyThisWeekHome,
  storyThisWeekInOps,
  storyThisWeekWorstCase,
} from "./this-week.fixtures";
import styles from "./this-week.stories.module.css";
import { ThisWeek, type ThisWeekProps } from "./this-week";

function ThisWeekStory({ size = "M", ...args }: ThisWeekProps) {
  return (
    <div className={styles.story} data-size={size}>
      <ThisWeek {...args} size={size} />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/ThisWeek",
  component: ThisWeek,
  args: {
    ...storyThisWeekHome,
    menu: { remove: { label: "Remove from Home", onRemove: fn() } },
  },
  render: (args) => <ThisWeekStory {...args} />,
} satisfies Meta<typeof ThisWeek>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: storyThisWeekGallery };
export const Large: Story = { args: { size: "L" } };
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <PhoneStoryShell>
        <ThisWeekStory {...args} />
      </PhoneStoryShell>
    </div>
  ),
};
export const WorstCase: Story = {
  args: { size: "L", deadlines: storyThisWeekWorstCase },
};
export const Empty: Story = { args: { size: "S", deadlines: [] } };
export const Loading: Story = {
  args: { size: "S", deadlines: [], state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "L", state: { kind: "stale", age: "2 h" } },
};
export const StaleEmptyScope: Story = {
  args: {
    size: "L",
    scopeIds: ["design"],
    state: { kind: "stale", age: "2 h" },
  },
};
export const PastOnly: Story = {
  args: {
    size: "L",
    scopeIds: ["crew"],
    deadlines: storyThisWeekWorstCase,
    seeAll: { onClick: fn() },
  },
};
export const SevenDayWindow: Story = {
  args: {
    size: "L",
    today: "2026-10-31",
    deadlines: storyThisWeekBoundaries,
  },
};

function Retry(args: ThisWeekProps) {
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
    <ThisWeekStory
      {...args}
      deadlines={status === "ready" ? args.deadlines : []}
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

export const FailedThenRetry: Story = {
  args: { size: "S" },
  render: Retry,
};

function SavedScope(args: ThisWeekProps) {
  const [scopeIds, setScopeIds] = useState(args.scopeIds ?? []);
  const [size, setSize] = useState<WidgetFrameDesktopSize>("S");
  return (
    <ThisWeekStory
      {...args}
      size={size}
      scopeIds={scopeIds}
      scope={scopeIds.map((id) => {
        const label = space(id)?.name ?? id;
        return {
          id,
          label,
          clearLabel: `Show every space, not only ${label}`,
          onClear: (cleared) => {
            setScopeIds((saved) => saved.filter((id) => id !== cleared));
          },
        };
      })}
      menu={{ ...args.menu, layout: { onResize: setSize } }}
    />
  );
}

export const Scoped: Story = { args: storyThisWeekInOps, render: SavedScope };
