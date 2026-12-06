import type { Meta, StoryObj } from "@storybook/react-vite";
import { SpaceOverviewStory } from "../../../../sample/space-overview-story";

const meta = {
  title: "Spaces/Live views/Widgets",
  component: SpaceOverviewStory,
  parameters: { layout: "fullscreen" },
} satisfies Meta<typeof SpaceOverviewStory>;
export default meta;
type Story = StoryObj<typeof meta>;

const phone = { viewport: { value: "phone", isRotated: false } };

export const S: Story = { name: "S", args: { widgetSize: "S" } };
export const M: Story = { name: "M", args: { widgetSize: "M" } };
export const L: Story = { name: "L", args: { widgetSize: "L" } };
export const Phone: Story = {
  name: "Phone",
  args: { widgetSize: "M", phone: true },
  globals: phone,
};
export const Empty: Story = {
  name: "Empty",
  args: { state: "empty-widgets", widgetSize: "M" },
};

export const Small: Story = { ...S, name: "Small" };
export const Medium: Story = { ...M, name: "Medium" };
export const Large: Story = { ...L, name: "Large" };
export const LiveNowPhone: Story = { ...Phone, name: "Live now on a phone" };

export const TasksPanel: Story = {
  name: "Tasks panel",
  args: { state: "live-tasks-panel" },
};
export const TasksPanelPhone: Story = {
  name: "Tasks panel on a phone",
  args: { state: "live-tasks-panel", phone: true },
  globals: phone,
};
