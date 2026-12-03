"use client";

import type { Meta, StoryObj } from "@storybook/react-vite";
import { ListChecks } from "lucide-react";
import { useState } from "react";
import { Card } from "../../../primitives/card";
import { Tray, TrayHeader } from "../../../primitives/tray";
import { PhoneStoryShell } from "../../story-data/phone-story-shell";
import { world } from "../../story-data/world";
import { PromptCopy, type PromptCopyProps } from "./prompt-copy";
import styles from "./prompt-copy-stories.module.css";

type StoryArgs = Omit<PromptCopyProps, "expired" | "onRenew">;

const task = world.tasks.find(({ key }) => key === "T-41");
if (!task)
  throw new Error(
    "A prompt that copies a task link needs a task from the shared records.",
  );

const shortLink = "lorebay.example.com/t/9kd3mx2q";
const prompt = {
  shortLink,
  text: `Pick up ${task.key}, ${task.title}. Open ${shortLink} for the task and its context.`,
};

const meta = {
  title: "Product/Shared/PromptCopy",
  component: PromptCopy,
  parameters: { layout: "centered" },
  args: { title: task.title, taskKey: task.key, agentName: task.agent, prompt },
  decorators: [
    (Story, { parameters }) =>
      parameters.phoneShell ? (
        <Story />
      ) : (
        <div className={styles.stage}>
          <Story />
        </div>
      ),
  ],
  beforeEach: ({ parameters }) => {
    const previous = Object.getOwnPropertyDescriptor(navigator, "clipboard");
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: {
        writeText() {
          if (parameters.clipboardRefused === true) {
            return Promise.reject(
              new DOMException("Clipboard access refused", "NotAllowedError"),
            );
          }
          return Promise.resolve();
        },
      },
    });
    return () => {
      if (previous) Object.defineProperty(navigator, "clipboard", previous);
      else Reflect.deleteProperty(navigator, "clipboard");
    };
  },
} satisfies Meta<StoryArgs>;

export default meta;
type Story = StoryObj<Omit<typeof meta, "component">>;

const copy: NonNullable<Story["play"]> = async ({ canvas, userEvent }) => {
  await userEvent.click(canvas.getByRole("button", { name: /^Copy/ }));
};

export const Idle: Story = {};

export const Copied: Story = { play: copy };

export const Refused: Story = {
  parameters: { clipboardRefused: true },
  play: copy,
};

function Renewal(args: StoryArgs) {
  const [renewed, setRenewed] = useState(false);
  return (
    <PromptCopy
      {...args}
      prompt={
        renewed
          ? {
              ...args.prompt,
              text: `${args.prompt.text} Read the latest checkpoint before continuing.`,
            }
          : args.prompt
      }
      expired={!renewed}
      onRenew={() => {
        setRenewed(true);
      }}
    />
  );
}

export const Expired: Story = { render: (args) => <Renewal {...args} /> };

export const OnPhone: Story = {
  args: { layout: "inline" },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "padded", phoneShell: true },
  render: (args) => (
    <PhoneStoryShell space="research" section="Tasks">
      <Tray>
        <TrayHeader icon={ListChecks} heading={<h2>Task</h2>} />
        <Card>
          <PromptCopy {...args} />
        </Card>
      </Tray>
    </PhoneStoryShell>
  ),
};

const longTitle =
  "Refunds for duplicate bank transfers awaiting reconciliation before the next payout review";

export const WorstCase: Story = {
  args: {
    title: longTitle,
    agentName: "Harbor International Payments and Reconciliation",
    prompt: {
      shortLink,
      text: `Pick up ${task.key}, ${longTitle}.\nOpen ${shortLink} for the task and its context.`,
    },
  },
  parameters: { clipboardRefused: true },
  play: copy,
};
