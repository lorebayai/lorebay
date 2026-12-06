import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalStory } from "../../../../sample/goal-story";

const meta = {
  title: "Spaces/Goals/Change card",
  component: GoalStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const ChangeFresh: Story = {
  name: "A change waiting for the owner",
  args: { state: "change-fresh" },
};

export const ChangeFreshPhone: Story = {
  name: "A change waiting for the owner, on a phone",
  args: { state: "change-fresh", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ChangeStale: Story = {
  name: "A stale change",
  args: { state: "change-stale" },
};

export const ChangeStalePhone: Story = {
  name: "A stale change on a phone",
  args: { state: "change-stale", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ChangeRevised: Story = {
  name: "Revised change",
  args: { state: "change-revised" },
};

export const ChangeRevisedPhone: Story = {
  name: "Change card · revised while open on a phone",
  args: { state: "change-revised", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
