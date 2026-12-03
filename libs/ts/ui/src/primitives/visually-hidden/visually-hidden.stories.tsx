import type { Meta, StoryObj } from "@storybook/react-vite";
import { VisuallyHidden } from "./visually-hidden";

const meta = {
  title: "Primitives/VisuallyHidden",
  component: VisuallyHidden,
  tags: ["autodocs"],
  args: {
    children: "Miles Carter requested changes on Crew release checklist",
  },
} satisfies Meta<typeof VisuallyHidden>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};
export const LongContent: Story = {
  args: {
    children:
      "Miles Carter requested changes on Crew release checklist for Crew setup for dispatchers at Rowanfield",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
