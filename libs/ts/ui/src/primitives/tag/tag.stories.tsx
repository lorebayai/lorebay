import type { Meta, StoryObj } from "@storybook/react-vite";
import { Lock } from "lucide-react";
import { Tag } from "./tag";
import styles from "./tag-stories.module.css";

const meta = {
  title: "Primitives/Tag",
  component: Tag,
  tags: ["autodocs"],
  args: { children: "Admin" },
} satisfies Meta<typeof Tag>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Boxed: Story = {
  render: () => (
    <div className={styles.set}>
      <Tag>Admin</Tag>
      <Tag>Agent</Tag>
      <Tag>Sample</Tag>
      <Tag icon={Lock}>reads only</Tag>
      <Tag>Owner</Tag>
    </div>
  ),
};

export const PlainRole: Story = {
  args: { variant: "plain", children: "Member" },
};

export const LongLabel: Story = {
  args: { children: "Setup link expires Tuesday, Dec 1" },
  render: (args) => (
    <div className={styles.set}>
      <Tag>Admin</Tag>
      <Tag {...args} />
    </div>
  ),
};
