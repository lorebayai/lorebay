import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalStory } from "../../../../sample/goal-story";

const meta = {
  title: "Spaces/Goals/Check this",
  component: GoalStory,
  parameters: { layout: "fullscreen" },
  args: { state: "default" },
} satisfies Meta<typeof GoalStory>;
export default meta;
type Story = StoryObj<typeof meta>;

export const CheckPassFail: Story = {
  name: "Check this",
  args: { state: "check-pass-fail" },
};

export const CheckPassFailPhone: Story = {
  name: "Check this on a phone",
  args: { state: "check-pass-fail", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckTarget: Story = {
  name: "Check this on a target check",
  args: { state: "check-target" },
};

export const CheckTargetPhone: Story = {
  name: "Check this on a target check, on a phone",
  args: { state: "check-target", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckTargetRefused: Story = {
  name: "Refused reading",
  args: { state: "check-target-refused" },
};

export const CheckTargetRefusedPhone: Story = {
  name: "Check this · refused reading on a phone",
  args: { state: "check-target-refused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckJudgment: Story = {
  name: "Check this as the decider",
  args: { state: "check-judgment" },
};

export const CheckJudgmentPhone: Story = {
  name: "Decider on a phone",
  args: { state: "check-judgment", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckJudgmentEvidence: Story = {
  name: "Add judgment evidence",
  args: { state: "check-judgment-evidence" },
};

export const CheckJudgmentEvidencePhone: Story = {
  name: "Add judgment evidence on a phone",
  args: { state: "check-judgment-evidence", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckRefused: Story = {
  name: "Wording changed",
  args: { state: "check-refused" },
};

export const CheckRefusedPhone: Story = {
  name: "Check this · wording changed on a phone",
  args: { state: "check-refused", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};
