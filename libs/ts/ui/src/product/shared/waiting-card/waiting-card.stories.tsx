import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  enlargedFrame,
  phoneViewport,
  sharedFrame,
  WaitingExample,
} from "../shared-parts.story-harness";

const meta = {
  title: "Product/Shared/WaitingCard",
  component: WaitingExample,
  decorators: [sharedFrame],
} satisfies Meta<typeof WaitingExample>;
export default meta;

type Story = StoryObj<typeof meta>;

export const Goal: Story = { args: { object: "goal", multiple: true } };
export const Task: Story = { args: { object: "task" } };
export const Answered: Story = { args: { object: "task", settled: true } };
export const Library: Story = { args: { object: "library" } };
export const Offer: Story = { args: { object: "task", copy: true } };
export const Receipt: Story = {
  args: { object: "goal", initiallyAnswered: true },
};
export const Empty: Story = { args: { object: "goal", initiallyEmpty: true } };
export const WorstCase: Story = {
  globals: phoneViewport,
  decorators: [enlargedFrame],
  args: { object: "library", worst: true },
};
