import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import type { WidgetFrameDesktopSize } from "../../../patterns/widget-frame";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { space } from "../../story-data/world";
import {
  storyFeedGallery,
  storyFeedHome,
  storyFeedInOps,
  storyFeedWorstCase,
} from "./feed.fixtures";
import styles from "./feed.stories.module.css";
import { Feed, type FeedProps } from "./feed";

function FeedStory({ wide, ...args }: FeedProps & { wide?: boolean }) {
  const [chosenSize, setChosenSize] = useState<WidgetFrameDesktopSize>();
  const size = chosenSize ?? args.size ?? "M";
  return (
    <div
      className={styles.story}
      data-size={size}
      data-wide={wide || undefined}
    >
      <Feed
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
  title: "Product/Widgets/Feed",
  component: Feed,
  args: storyFeedHome,
  render: (args) => <FeedStory {...args} />,
} satisfies Meta<typeof Feed>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: storyFeedGallery };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const UnseenFirst: Story = {
  args: { size: "L", defaultOrder: "unseen-first" },
};
export const Phone: Story = {
  args: { size: "phone", defaultOrder: "unseen-first" },
  globals: { viewport: { value: "phone", isRotated: false } },
  render: (args) => (
    <div className={styles.phone}>
      <PhoneStoryShell>
        <FeedStory {...args} />
      </PhoneStoryShell>
    </div>
  ),
};
export const InOps: Story = {
  args: { ...storyFeedInOps, size: "M", menu: { onAddToHome: fn() } },
  render: (args) => <FeedStory {...args} wide />,
};
export const WorstCase: Story = {
  args: { events: storyFeedWorstCase, size: "L" },
  render: (args) => <FeedStory {...args} wide />,
};
export const Empty: Story = { args: { size: "S", events: [] } };
export const Loading: Story = {
  args: { size: "S", events: [], state: { kind: "loading" } },
};
export const Stale: Story = {
  args: { size: "L", state: { kind: "stale", age: "2 h" } },
};

function Retry(args: FeedProps) {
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
    <FeedStory
      {...args}
      events={status === "ready" ? args.events : []}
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

function SavedScope(args: FeedProps) {
  const [spaceIds, setSpaceIds] = useState(["research"]);
  return (
    <FeedStory
      {...args}
      filters={{ spaceIds }}
      scope={spaceIds.map((id) => ({
        id,
        label: space(id)?.name ?? id,
        onClear: (id) => {
          setSpaceIds((selected) =>
            selected.filter((spaceId) => spaceId !== id),
          );
        },
      }))}
    />
  );
}

export const Scoped: Story = { args: { size: "M" }, render: SavedScope };
