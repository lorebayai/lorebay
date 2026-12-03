import type { Meta, StoryObj } from "@storybook/react-vite";
import { BulkActionBar } from "./bulk-action-bar";
import { DockedExample, FilesExample } from "./bulk-action-bar.examples";

const meta = {
  title: "Patterns/BulkActionBar",
  component: BulkActionBar,
  tags: ["autodocs"],
  parameters: { layout: "padded" },
} satisfies Meta<typeof BulkActionBar>;
export default meta;
type Story = StoryObj;

export const Docked: Story = { render: () => <DockedExample /> };
export const NoSelection: Story = {
  render: () => <DockedExample initial="none" />,
};
export const AfterMark: Story = {
  render: () => <DockedExample initial="marked" />,
};
export const Phone: Story = { render: () => <FilesExample /> };
export const PhoneNoSelection: Story = {
  render: () => <FilesExample none />,
};
export const LongContent: Story = { render: () => <FilesExample long /> };
