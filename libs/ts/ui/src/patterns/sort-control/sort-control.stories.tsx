import type { Meta, StoryObj } from "@storybook/react-vite";
import { LongLabelExample, NamedExample } from "./sort-control.examples";

const meta = {
  title: "Patterns/SortControl",
  component: NamedExample,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof NamedExample>;

export default meta;
type Story = StoryObj<typeof meta>;

export const NamedOrders: Story = {};
export const NamedMenu: Story = { args: { defaultOpen: true } };
export const OpenOnPhone: Story = {
  args: { phone: true, defaultOpen: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Disabled: Story = { args: { disabled: true } };
export const LongLabel: Story = { render: () => <LongLabelExample /> };
