import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import {
  storySinceYouLookedFirstVisit,
  storySinceYouLookedHome,
  storySinceYouLookedInOps,
  storySinceYouLookedWorstCase,
} from "./since-you-looked.fixtures";
import styles from "./since-you-looked.stories.module.css";
import { SinceYouLooked, type SinceYouLookedProps } from "./since-you-looked";

function WidgetStory({
  wide,
  ...args
}: SinceYouLookedProps & { wide?: boolean }) {
  const [chosenSize, setChosenSize] = useState<WidgetFrameDesktopSize>();
  const size = chosenSize ?? args.size ?? "M";
  return (
    <div
      className={styles.story}
      data-size={size}
      data-wide={wide || undefined}
    >
      <SinceYouLooked
        {...args}
        size={size}
        menu={{
          ...args.menu,
          layout: { onResize: setChosenSize, ...args.menu?.layout },
        }}
      />
    </div>
  );
}

const meta = {
  title: "Product/Widgets/SinceYouLooked",
  component: SinceYouLooked,
  args: storySinceYouLookedHome,
  render: (args) => <WidgetStory {...args} />,
} satisfies Meta<typeof SinceYouLooked>;

export default meta;
type Story = StoryObj<SinceYouLookedProps>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const ByKind: Story = {
  args: { size: "M", defaultOrder: "by-kind" },
};
export const Empty: Story = { args: { size: "S", changes: [] } };
export const FirstVisit: Story = {
  args: { ...storySinceYouLookedFirstVisit, size: "M" },
  render: (args) => <WidgetStory {...args} wide />,
};
export const InOps: Story = {
  args: {
    ...storySinceYouLookedInOps,
    size: "M",
    menu: { onAddToHome: fn() },
  },
  render: (args) => <WidgetStory {...args} wide />,
};
export const WorstCase: Story = {
  args: { ...storySinceYouLookedWorstCase, size: "L" },
};
export const Loading: Story = {
  args: { size: "S", changes: [], state: { kind: "loading" } },
};

function PhoneStory(args: SinceYouLookedProps) {
  return (
    <div className={styles.phone}>
      <PhoneStoryShell space={args.space?.id}>
        <WidgetStory {...args} />
      </PhoneStoryShell>
    </div>
  );
}

export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: PhoneStory,
};
export const PhoneInOps: Story = {
  ...Phone,
  args: {
    ...storySinceYouLookedInOps,
    size: "phone",
    menu: { onAddToHome: fn() },
  },
};

function Retry(args: SinceYouLookedProps) {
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
      changes={state === "ready" ? args.changes : []}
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
  render: Retry,
};

function SavedScope(args: SinceYouLookedProps) {
  const [ids, setIds] = useState(["research", "crew"]);
  return (
    <WidgetStory
      {...args}
      scopeIds={ids}
      scope={ids.map((id) => ({
        id,
        label: args.changes.find((space) => space.id === id)?.name ?? id,
        onClear: (id) => {
          setIds((ids) => ids.filter((spaceId) => spaceId !== id));
        },
      }))}
    />
  );
}

export const Scoped: Story = {
  args: { size: "M", headingLevel: 2 },
  render: SavedScope,
};
