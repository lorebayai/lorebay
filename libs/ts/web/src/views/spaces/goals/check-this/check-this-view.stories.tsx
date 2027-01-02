import { IntlProvider, useMessages } from "#translator";
import type { Meta, StoryObj } from "@storybook/react-vite";
import { GoalStory } from "../../../../sample/goal-story";
import { germanUploadMessages } from "../../../../sample/task-uploads";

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

export const CheckFileChosen: Story = {
  name: "Check this · file chosen",
  args: { state: "check-file-chosen" },
};

export const CheckFileChosenPhone: Story = {
  name: "Check this · file chosen on a phone",
  args: { state: "check-file-chosen", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckFileSending: Story = {
  name: "Check this · file sending",
  args: { state: "check-file-sending" },
};

export const CheckFileProgress: Story = {
  name: "Check this · file progress",
  args: { state: "check-file-progress" },
};

export const CheckFileNetwork: Story = {
  name: "Check this · file connection failure",
  args: { state: "check-file-network" },
};

export const CheckFileNetworkPhone: Story = {
  name: "Check this · file connection failure on a phone",
  args: { state: "check-file-network", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const CheckFileFailed: Story = {
  name: "Check this · file failed",
  args: { state: "check-file-failed" },
};

export const CheckFileTooBig: Story = {
  name: "Check this · file too big",
  args: { state: "check-file-too-big" },
};

export const CheckFileLongPhone: Story = {
  name: "Check this · long file name on a phone",
  args: { state: "check-file-long", phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  decorators: [
    function GermanUploadText(StoryView) {
      const messages = useMessages() as {
        web: { taskFiles: Record<string, string> };
      };
      return (
        <IntlProvider
          locale="de"
          messages={{
            ...messages,
            web: {
              ...messages.web,
              taskFiles: { ...messages.web.taskFiles, ...germanUploadMessages },
            },
          }}
        >
          <StoryView />
        </IntlProvider>
      );
    },
  ],
};
