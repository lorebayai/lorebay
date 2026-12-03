import type { Meta, StoryObj } from "@storybook/react-vite";
import { Check } from "lucide-react";
import { Icon } from "./icon";

const meta = {
  title: "Foundations/Icon",
  component: Icon,
  tags: ["autodocs"],
  args: { icon: Check },
} satisfies Meta<typeof Icon>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Small: Story = {};
export const Medium: Story = { args: { size: "md" } };
export const Labelled: Story = { args: { label: "Deploy checklist approved" } };
