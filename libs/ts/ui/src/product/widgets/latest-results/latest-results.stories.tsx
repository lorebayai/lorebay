import type { Meta, StoryObj } from "@storybook/react-vite";
import { useEffect, useState } from "react";
import { fn } from "storybook/test";
import { LatestResults, type LatestResultsProps } from "./latest-results";
import {
  storyLatestResultsInOps,
  storyLatestResultsInput,
  storyLatestResultsMany,
  storyLatestResultsWorstCase,
} from "./latest-results.fixtures";
import styles from "./latest-results.stories.module.css";

const emptyData = { results: [], historicalArrivals: [] } satisfies Pick<
  LatestResultsProps,
  "results" | "historicalArrivals"
>;

const meta = {
  title: "Product/Widgets/LatestResults",
  component: LatestResults,
  args: {
    ...storyLatestResultsInput,
    onOrderChange: fn(),
  },
  decorators: [
    (Story, { args }) => (
      <div className={styles.story} data-size={args.size ?? "M"}>
        <Story />
      </div>
    ),
  ],
} satisfies Meta<typeof LatestResults>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = { args: { size: "S" } };
export const Medium: Story = { args: { size: "M" } };
export const Large: Story = { args: { size: "L" } };
export const MoreThanShown: Story = { args: { size: "M", atLeast: true } };
export const HistoricalArrivals: Story = {
  args: { size: "L", results: [], scopeIds: ["crew"] },
};
export const Phone: Story = {
  args: { size: "phone" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Files: Story = {
  args: { size: "L", variant: "cover-shelf", onOpenResult: fn() },
};
export const FilesOnPhone: Story = {
  args: { size: "phone", variant: "cover-shelf", onOpenResult: fn() },
};
export const FilesManyResults: Story = {
  args: {
    size: "L",
    variant: "cover-shelf",
    results: storyLatestResultsMany,
    onOpenResult: fn(),
  },
};
export const FilesManyResultsOnPhone: Story = {
  args: {
    size: "phone",
    variant: "cover-shelf",
    results: storyLatestResultsMany,
    limit: storyLatestResultsMany.length,
    onOpenResult: fn(),
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const FilesWorstCase: Story = {
  args: {
    size: "phone",
    variant: "cover-shelf",
    ...storyLatestResultsWorstCase,
    onOpenResult: fn(),
  },
};
export const Empty: Story = { args: { size: "S", ...emptyData } };
export const Loading: Story = {
  args: { size: "S", ...emptyData, state: { kind: "loading" } },
};

function RetryLatestResults(args: LatestResultsProps) {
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
    <LatestResults
      {...args}
      {...(state === "ready" ? {} : emptyData)}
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
  render: (args) => <RetryLatestResults {...args} />,
};
export const WorstCase: Story = {
  args: { size: "S", ...storyLatestResultsWorstCase },
};
export const InSpace: Story = {
  args: { size: "M", ...storyLatestResultsInOps },
};
export const Stale: Story = {
  args: { size: "S", state: { kind: "stale", age: "2 h" } },
};

function ScopedLatestResults(args: LatestResultsProps) {
  const [scoped, setScoped] = useState(true);
  return (
    <LatestResults
      {...args}
      scopeIds={scoped ? ["crew"] : undefined}
      scope={
        scoped
          ? [
              {
                id: "crew",
                label: "Crew launch",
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
  args: { size: "L", headingLevel: 2 },
  render: (args) => <ScopedLatestResults {...args} />,
};
