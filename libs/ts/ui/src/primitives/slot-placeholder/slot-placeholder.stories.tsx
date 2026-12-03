import type { Meta, StoryObj } from "@storybook/react-vite";
import { SlotPlaceholder } from "./slot-placeholder";

const meta = {
  title: "Primitives/SlotPlaceholder",
  component: SlotPlaceholder,
  tags: ["autodocs"],
} satisfies Meta<typeof SlotPlaceholder>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Inline: Story = {
  args: { name: "settingsNavItems" },
};

export const Block: Story = {
  args: { name: "membersHeader", layout: "block" },
};

export const LongNameOnPhone: Story = {
  args: { name: "agentRegistryRowEnd" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
