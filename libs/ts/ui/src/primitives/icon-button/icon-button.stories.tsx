import type { Meta, StoryObj } from "@storybook/react-vite";
import { Archive, Check, ChevronRight, Ellipsis, Search } from "lucide-react";
import { GoalActionsStory } from "./goal-actions-story";
import { IconButton } from "./icon-button";
import styles from "./icon-button-stories.module.css";

const meta = {
  title: "Primitives/IconButton",
  component: IconButton,
  tags: ["autodocs"],
  args: { icon: Check, label: "Approve page" },
} satisfies Meta<typeof IconButton>;

export default meta;
type Story = StoryObj<typeof meta>;

export const Ghost: Story = {};
export const Secondary: Story = { args: { variant: "secondary" } };
export const Disabled: Story = { args: { disabled: true } };
export const FocusableDisabled: Story = {
  args: {
    icon: Archive,
    label: "Archive Vendor payments",
    disabled: true,
    focusableWhenDisabled: true,
  },
};
export const Loading: Story = {
  args: { icon: ChevronRight, label: "Loading more chapters", loading: true },
};
export const LoadingSecondary: Story = {
  args: { ...Loading.args, variant: "secondary" },
};
export const Pressed: Story = { args: { "aria-pressed": true } };
export const GoalActions: Story = { render: () => <GoalActionsStory /> };
export const OnPhone: Story = {
  args: { icon: Search, label: "Search" },
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const Small: Story = { args: { size: "sm" } };
export const Medium: Story = { args: { size: "md" } };
export const PageAction: Story = { args: { size: "page-action" } };
export const Touch: Story = { args: { size: "touch" } };
export const PageActionOnPhone: Story = {
  ...PageAction,
  globals: { viewport: { value: "phone", isRotated: false } },
};
export const LongLabel: Story = {
  args: { label: "Approve page: Crew setup for dispatchers at Rowanfield" },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Sizes: Story = {
  render: (args) => (
    <div className={styles.sizes}>
      <div className={styles.example}>
        <IconButton {...args} size="sm" />
        <span>Small</span>
      </div>
      <div className={styles.example}>
        <IconButton {...args} size="md" />
        <span>Medium</span>
      </div>
    </div>
  ),
};

export const SettingsRowAction: Story = {
  args: { icon: Ellipsis, label: "More for Rowanfield", size: "page-action" },
};

export const SettingsRowActionOnPhone: Story = {
  ...SettingsRowAction,
  globals: { viewport: { value: "phone", isRotated: false } },
};
