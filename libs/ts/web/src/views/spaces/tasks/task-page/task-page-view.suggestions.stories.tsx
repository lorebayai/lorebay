import type { Meta, StoryObj } from "@storybook/react-vite";
import { TaskStory } from "../../../../sample/task-story";

const meta = {
  title: "Spaces/Tasks/Suggestions/Task record",
  component: TaskStory,
  parameters: { layout: "fullscreen" },
  args: { state: "review" },
} satisfies Meta<typeof TaskStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const Suggest: Story = { name: "Suggest", args: { state: "suggest" } };

export const SuggestPhone: Story = {
  name: "Suggest on a phone",
  args: { state: "suggest", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestionWaiting: Story = {
  name: "Suggestions and their receipts",
  args: { state: "suggestion-waiting" },
};

export const SuggestionWaitingPhone: Story = {
  name: "Suggestions and their receipts on a phone",
  args: { state: "suggestion-waiting", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestionPickedUp: Story = {
  name: "Suggestion · picked up",
  args: { state: "suggestion-picked-up" },
};

export const SuggestionPickedUpPhone: Story = {
  name: "Suggestion · picked up on a phone",
  args: { state: "suggestion-picked-up", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestionAddressed: Story = {
  name: "Suggestion · addressed",
  args: { state: "suggestion-addressed" },
};

export const SuggestionAddressedPhone: Story = {
  name: "Suggestion · addressed on a phone",
  args: { state: "suggestion-addressed", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const SuggestionDeclined: Story = {
  name: "Suggestion · not taken up",
  args: { state: "suggestion-declined" },
};

export const SuggestionDeclinedPhone: Story = {
  name: "Suggestion · not taken up on a phone",
  args: { state: "suggestion-declined", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
