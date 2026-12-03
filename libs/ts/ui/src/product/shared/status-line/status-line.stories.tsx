import type { Meta, StoryObj } from "@storybook/react-vite";
import { Check, Circle, TriangleAlert, X } from "lucide-react";
import {
  enlargedFrame,
  entry,
  goal,
  longName,
  longWord,
  phoneViewport,
  sharedFrame,
  task,
} from "../shared-parts.story-harness";
import { StatusLine } from "./status-line";

const meta = {
  title: "Product/Shared/StatusLine",
  component: StatusLine,
  decorators: [sharedFrame],
} satisfies Meta<typeof StatusLine>;
export default meta;

type Story = StoryObj<typeof meta>;

export const Goal: Story = {
  args: {
    icon: X,
    tone: "off",
    word: "Off track",
    reason: goal.checks[0]?.text,
    additional: "A decision is still waiting.",
  },
};

export const Task: Story = {
  args: {
    icon: Circle,
    tone: "quiet",
    word: task.state,
    reason: task.now,
  },
};

export const Library: Story = {
  args: {
    icon: TriangleAlert,
    tone: "risk",
    word: "1 to fix",
    reason: `In ${entry.title}`,
  },
  render: (args) => (
    <StatusLine
      {...args}
      onOpen={() => {
        document.getElementById("library-reason")?.focus();
      }}
      reason={
        <span id="library-reason" tabIndex={-1}>
          {args.reason}
        </span>
      }
    />
  ),
};

export const Clear: Story = {
  args: {
    icon: Check,
    tone: "on",
    word: "Nothing to fix",
  },
};

export const WorstCase: Story = {
  globals: phoneViewport,
  decorators: [enlargedFrame],
  args: {
    icon: TriangleAlert,
    tone: "info",
    word: longWord,
    reason: longName,
    additional: `${longName} · ${longWord}`,
  },
};
