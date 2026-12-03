import type { Meta, StoryObj } from "@storybook/react-vite";
import {
  enlargedFrame,
  narrowFrame,
  narrowOptions,
  narrowViewport,
  sharedFrame,
} from "../library.story-harness";
import { AgeLine } from "./age-line";

const meta = {
  title: "Product/Knowledge/AgeLine",
  component: AgeLine,
  decorators: [sharedFrame],
} satisfies Meta<typeof AgeLine>;
export default meta;
type Story = StoryObj<typeof meta>;

export const AllBuckets: Story = { args: { hours: [3, 20, 41, 96, 240] } };

export const OneChange: Story = { args: { hours: [20] } };

export const Empty: Story = { args: { hours: [] } };

export const OnPhone: Story = {
  args: { ...AllBuckets.args, phone: true },
  globals: narrowViewport,
  parameters: narrowOptions,
  decorators: [narrowFrame],
};

export const WorstCase: Story = {
  args: {
    hours: Array.from({ length: 450 }, (_, index) => index * 7),
    phone: true,
  },
  globals: narrowViewport,
  parameters: narrowOptions,
  decorators: [narrowFrame, enlargedFrame],
};
