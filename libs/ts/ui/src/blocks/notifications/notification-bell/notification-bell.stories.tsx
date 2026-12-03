import type { Meta, StoryObj } from "@storybook/react-vite";
import { InboxExample } from "../inbox-panel/inbox-panel.stories";
import { NotificationBell } from "./notification-bell";

const meta = {
  title: "Blocks/Notifications/NotificationBell",
  component: NotificationBell,
  tags: ["autodocs"],
  args: {
    label: "Notifications, 3 unseen",
    unseenCount: 3,
    children: null,
  },
  render: (args) => <InboxExample bell={args} />,
} satisfies Meta<typeof NotificationBell>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const NoUnseen: Story = {
  args: { label: "Notifications, none unseen", unseenCount: 0 },
};

export const ManyUnseen: Story = {
  args: { label: "Notifications, 128 unseen", unseenCount: 128 },
};

export const Open: Story = { args: { defaultOpen: true } };

export const OpenOnPhone: Story = {
  args: { defaultOpen: true, presentation: "sheet" },
  globals: { viewport: { value: "phone", isRotated: false } },
  parameters: { viewport: { defaultViewport: "phone" } },
};
