import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import { LoadMore, type LoadMoreProps, type LoadMoreState } from "./load-more";

const pageSize = 10;

function EventList({
  count = pageSize,
  ...props
}: LoadMoreProps & { count?: number }) {
  const events = Array.from(
    { length: count },
    (_, index) => `Event ${String(index + 1)}`,
  );
  return (
    <div style={{ maxInlineSize: "var(--space-reading-max)" }}>
      <ul
        role="list"
        aria-label="Events"
        style={{ margin: 0, padding: 0, listStyle: "none" }}
      >
        {events.map((event) => (
          <li
            key={event}
            style={{
              borderBlockEnd:
                "var(--space-border) solid var(--color-outline-subtle)",
              paddingBlock: "var(--space-xs)",
            }}
          >
            {event}
          </li>
        ))}
      </ul>
      <LoadMore {...props} />
    </div>
  );
}

function InteractiveEventList(args: LoadMoreProps) {
  const [state, setState] = useState<LoadMoreState>("more");
  const [count, setCount] = useState(pageSize);
  const [firstAttempt, setFirstAttempt] = useState(true);

  useEffect(() => {
    if (state !== "loading") return;
    const timer = setTimeout(() => {
      if (firstAttempt) {
        setFirstAttempt(false);
        setState("failed");
        return;
      }
      const nextCount = count + pageSize;
      setCount(nextCount);
      setState(nextCount === 3 * pageSize ? "end" : "more");
    }, 800);
    return () => {
      clearTimeout(timer);
    };
  }, [state, count, firstAttempt]);

  return (
    <EventList
      {...args}
      count={count}
      state={state}
      onLoad={() => {
        setState("loading");
      }}
    />
  );
}

const meta = {
  title: "Patterns/LoadMore",
  component: LoadMore,
  tags: ["autodocs"],
  args: {
    state: "more",
    label: "Load more events",
    loadingLabel: "Loading more events",
    failedLabel: "Couldn't load more events.",
    onLoad: fn(),
  },
  render: (args) => <EventList {...args} />,
} satisfies Meta<typeof LoadMore>;

export default meta;
type Story = StoryObj<typeof meta>;

export const More: Story = {};

export const Loading: Story = { args: { state: "loading" } };

export const Failed: Story = { args: { state: "failed" } };

export const End: Story = { args: { state: "end" } };

export const Interactive: Story = {
  render: (args) => <InteractiveEventList {...args} />,
};

export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: Failed.args,
};

export const LongLabelPhone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  args: { label: "Load more events from every connected source" },
};

export const Dark: Story = {
  globals: { theme: "dark" },
};

export const RightToLeft: Story = {
  render: (args) => (
    <div dir="rtl">
      <EventList {...args} />
    </div>
  ),
};
