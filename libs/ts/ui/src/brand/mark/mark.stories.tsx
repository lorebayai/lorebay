import type { Meta, StoryObj } from "@storybook/react-vite";
import { Mark } from "./mark";

const meta = {
  title: "Brand/Mark",
  component: Mark,
  tags: ["autodocs"],
} satisfies Meta<typeof Mark>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Medium: Story = {};
export const Large: Story = { args: { size: "lg" } };
