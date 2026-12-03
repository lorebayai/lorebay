import type { Meta, StoryObj } from "@storybook/react-vite";
import { GroupedExample, TabbedExample } from "./list-page.examples";

const meta = {
  title: "Patterns/ListPage",
  parameters: { layout: "fullscreen" },
} satisfies Meta;

export default meta;
type Story = StoryObj<typeof meta>;

export const Grouped: Story = { render: () => <GroupedExample /> };
export const WorstCase: Story = { render: () => <GroupedExample worst /> };
export const Empty: Story = { render: () => <GroupedExample mode="empty" /> };
export const Loading: Story = {
  render: () => <GroupedExample mode="loading" />,
};
export const Filtered: Story = {
  render: () => <GroupedExample mode="filtered" />,
};
export const Tabbed: Story = { render: () => <TabbedExample /> };
export const Admins: Story = {
  render: () => <TabbedExample defaultValue="admins" />,
};
export const Phone: Story = {
  globals: { viewport: { value: "phone", isRotated: false } },
  render: () => <GroupedExample />,
};
