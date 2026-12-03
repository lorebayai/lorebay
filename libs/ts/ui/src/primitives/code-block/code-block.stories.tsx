import type { Meta, StoryObj } from "@storybook/react-vite";
import { CodeBlock } from "./code-block";
import {
  CommandExample,
  joinPrompt,
  PhonePromptExample,
  PromptExample,
  ShownOnceExample,
  taskJson,
} from "./code-block.examples";

const meta = {
  title: "Primitives/CodeBlock",
  component: CodeBlock,
  tags: ["autodocs"],
} satisfies Meta<typeof CodeBlock>;
export default meta;
type Story = StoryObj;

const ops = { org: "Rowanfield", space: "Customer research" };
const longNames = {
  org: "株式会社ローワンフィールド",
  space: "Customer support and operations",
};
const task = { key: "T-41", state: "Working" };

export const Command: Story = { render: () => <CommandExample /> };

export const MultilinePrompt: Story = {
  render: () => <PromptExample space={ops.space} text={joinPrompt(ops)} />,
};

export const ShownOnce: Story = {
  render: () => <ShownOnceExample taskKey={task.key} text={taskJson(task)} />,
};

export const OnPhone: Story = {
  render: () => <PhonePromptExample space={ops.space} text={joinPrompt(ops)} />,
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WorstCaseCommand: Story = {
  render: () => <CommandExample worst />,
};

export const WorstCasePrompt: Story = {
  render: () => (
    <PromptExample space={longNames.space} text={joinPrompt(longNames)} />
  ),
};

export const WorstCaseShownOnce: Story = {
  render: () => (
    <ShownOnceExample
      worst
      taskKey={task.key}
      text={taskJson({ ...task, meanwhile: "Matching the other orders" })}
    />
  ),
};

export const WorstCasePhone: Story = {
  ...OnPhone,
  render: () => (
    <PhonePromptExample space={longNames.space} text={joinPrompt(longNames)} />
  ),
};

export const Disabled: Story = { render: () => <CommandExample disabled /> };
