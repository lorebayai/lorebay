import type { Meta, StoryObj } from "@storybook/react-vite";
import { Menu } from "./menu";
import { RowActionsExample, ViewOptionsExample } from "./menu.examples";

const meta = {
  title: "Primitives/Menu",
  component: Menu,
  tags: ["autodocs"],
} satisfies Meta<typeof Menu>;

export default meta;
type Story = StoryObj<typeof meta>;

export const RowActions: Story = {
  tags: ["rtl"],
  render: () => <RowActionsExample />,
};
export const ViewOptions: Story = { render: () => <ViewOptionsExample /> };
export const OpenOnPhone: Story = {
  render: () => <RowActionsExample presentation="sheet" />,
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { layout: "fullscreen" },
};
export const WorstCase: Story = {
  render: () => (
    <RowActionsExample owner="Maximiliana Oyelaran-Featherstonehaugh" worst />
  ),
};
export const Disabled: Story = {
  render: () => <RowActionsExample disabled defaultOpen={false} />,
};
