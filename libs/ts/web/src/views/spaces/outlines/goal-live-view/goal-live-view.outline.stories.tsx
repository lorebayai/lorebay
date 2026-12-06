import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalLiveStory } from "../../../../sample/goal-live-story";

const meta = {
  title: "Spaces/Live views/Outline/Goal live view",
  component: GoalLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "after" },
} satisfies Meta<typeof GoalLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Outline: Story = {
  name: "Goal live view outline",
  args: { state: "outline" },
};

export const OutlinePhone: Story = {
  name: "Goal live view outline on a phone",
  args: { state: "outline", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
