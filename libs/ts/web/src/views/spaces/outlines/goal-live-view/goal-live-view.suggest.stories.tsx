import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalLiveStory } from "../../../../sample/goal-live-story";

const meta = {
  title: "Spaces/Live views/Suggest/Goal",
  component: GoalLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "after" },
} satisfies Meta<typeof GoalLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Suggest: Story = {
  name: "Suggest on a goal",
  args: { state: "suggest" },
};

export const SuggestPhone: Story = {
  name: "Suggest from the canvas on a phone",
  args: { state: "suggest", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Outdated: Story = {
  name: "Outdated suggestion",
  args: { state: "outdated" },
};

export const OutdatedPhone: Story = {
  name: "Suggestion anchor outdated on a phone",
  args: { state: "outdated", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
