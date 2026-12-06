import type { Meta, StoryObj } from "@storybook/react-vite";
import { KnowledgeEntryStory } from "../../../../sample/knowledge-entry-story";
const meta = {
  title: "Spaces/Knowledge/Review/Entry decisions",
  component: KnowledgeEntryStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof KnowledgeEntryStory>;
export default meta;
type Story = StoryObj<typeof meta>;
function story(state: string, phone = false): Story {
  return {
    args: { state, phone },
    globals: phone
      ? { viewport: { value: "phone", isRotated: false } }
      : undefined,
  };
}
export const ReviewRule: Story = {
  ...story("review-rule"),
  name: "Rule review",
};
export const ReviewRulePhone: Story = {
  ...story("review-rule", true),
  name: "Rule review on a phone",
};
export const ReviewCrew: Story = {
  ...story("review-crew"),
  name: "Crew plan limits review",
};
export const ReviewCrewPhone: Story = {
  ...story("review-crew", true),
  name: "Review Crew Phone",
};
export const RuleConfirm: Story = {
  ...story("rule-confirm"),
  name: "Rule Confirm",
};
export const RuleConfirmPhone: Story = {
  ...story("rule-confirm", true),
  name: "Rule Confirm Phone",
};
