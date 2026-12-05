import type { Meta, StoryObj } from "@storybook/react-vite";
import { TaskLiveStory } from "../../../../sample/task-live-story";

const meta = {
  title: "Spaces/Live views/Suggest/Task",
  component: TaskLiveStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof TaskLiveStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Suggest: Story = {
  name: "Suggest on a task",
  args: { state: "suggest" },
};

export const SuggestPhone: Story = {
  name: "Suggest on a task on a phone",
  args: { state: "suggest", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
