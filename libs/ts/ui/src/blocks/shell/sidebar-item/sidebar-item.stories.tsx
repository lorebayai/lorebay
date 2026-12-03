import type { Meta, StoryObj } from "@storybook/react-vite";
import { FileText, MessageSquareText } from "lucide-react";
import { SidebarItem } from "./sidebar-item";
import styles from "./sidebar-item.module.css";

const meta = {
  title: "Blocks/Shell/SidebarItem",
  component: SidebarItem,
  tags: ["autodocs"],
  decorators: [
    (Story) => (
      <nav aria-label="Workspace navigation">
        <ul className={styles.example}>
          <Story />
        </ul>
      </nav>
    ),
  ],
  args: { icon: FileText, href: "#pages", children: "Pages" },
} satisfies Meta<typeof SidebarItem>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Default: Story = {};

export const Current: Story = {
  args: { current: true },
};

export const LongContent: Story = {
  args: {
    icon: MessageSquareText,
    href: "#reviews",
    children: "Incident reviews and postmortems",
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};
