import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalsListStory } from "../../../../sample/goals-list-story";

const meta = {
  title: "Spaces/Goals/New goal/From the Goals list",
  component: GoalsListStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalsListStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Create: Story = { name: "New goal", args: { state: "create" } };

export const CreatePhone: Story = {
  name: "New goal on a phone",
  args: { state: "create", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CreateSettings: Story = {
  name: "More goal settings",
  args: { state: "create-settings" },
};

export const CreateSettingsPhone: Story = {
  name: "More goal settings on a phone",
  args: { state: "create-settings", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CreateTarget: Story = {
  name: "New goal with a target check",
  args: { state: "create-target" },
};

export const CreateTargetPhone: Story = {
  name: "New goal with a target check on a phone",
  args: { state: "create-target", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CreateJudgment: Story = {
  name: "New goal with a judgment check",
  args: { state: "create-judgment" },
};

export const CreateJudgmentPhone: Story = {
  name: "New goal with a judgment check on a phone",
  args: { state: "create-judgment", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CreateRepeats: Story = {
  name: "Repeating goal",
  args: { state: "create-repeats" },
};

export const CreateRepeatsPhone: Story = {
  name: "Repeating goal on a phone",
  args: { state: "create-repeats", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
