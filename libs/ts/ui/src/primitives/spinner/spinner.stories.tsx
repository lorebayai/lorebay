import type { Meta, StoryObj } from "@storybook/react-vite";
import { Spinner } from "./spinner";

const meta = {
  title: "Primitives/Spinner",
  component: Spinner,
  tags: ["autodocs"],
} satisfies Meta<typeof Spinner>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = {};
export const Medium: Story = { args: { size: "md" } };
export const Labelled: Story = {
  args: { label: "Saving changes" },
  parameters: {
    docs: {
      description: {
        story:
          "The label names the loading status for assistive technology. It is intentionally hidden rather than painted beside the spinner.",
      },
    },
  },
};
export const LongContent: Story = {
  args: {
    label: "Saving changes to Crew setup for dispatchers at Rowanfield",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: {
    docs: {
      description: {
        story:
          "A longer accessible label identifies what is being saved without adding visible text or changing the spinner's size.",
      },
    },
  },
};
