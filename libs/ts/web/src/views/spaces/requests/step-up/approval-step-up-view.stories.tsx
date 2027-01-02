import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn } from "storybook/test";
import { readToEnd } from "../../../../sample/story-read-first";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  approvalStepUpReceipt,
  sampleApprovalStepUp,
  sampleControlApprovalStepUp,
  sampleSpacelessControlApprovalStepUp,
} from "../../../../sample/approval-step-up";
import { ApprovalStepUpView } from "./approval-step-up-view";
import { initialCardState } from "./rule-step-up-model";

const meta = {
  title: "Spaces/Requests/From a coding tool/Approval step-up",
  component: ApprovalStepUpView,
  parameters: { layout: "fullscreen" },
  args: {
    model: sampleApprovalStepUp,
    phone: false,
    online: true,
    navigation: sampleNavigation(sharedFrame, fn()),
    card: initialCardState,
    onApprove: fn(),
    onDecline: fn(),
    onMode: fn(),
    onPassword: fn(),
    onClearError: fn(),
    onRetryOnline: fn(),
    onReload: fn(),
  },
  render: function Story(args) {
    const [card, setCard] = useState(args.card);
    return (
      <ApprovalStepUpView
        {...args}
        card={card}
        onMode={(mode) => {
          setCard({ ...initialCardState, mode });
        }}
        onPassword={(password) => {
          setCard((current) => ({ ...current, password }));
        }}
        onApprove={() => {
          setCard((current) => ({
            ...current,
            mode: "confirming",
            needsPassword: true,
          }));
          args.onApprove();
        }}
      />
    );
  },
} satisfies Meta<typeof ApprovalStepUpView>;

export default meta;
type Story = StoryObj<typeof meta>;

const passwordCard = {
  ...initialCardState,
  mode: "confirming" as const,
  needsPassword: true,
};

export const GateApproval: Story = {
  name: "Gate approval",
  play: async ({ canvas }) => {
    await readToEnd(canvas);
    await expect(
      await canvas.findByRole("button", { name: "Approve" }),
    ).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Decline" })).toBeVisible();
  },
};

export const GateApprovalPhone: Story = {
  name: "Gate approval on a phone",
  args: { phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: GateApproval.play,
};

export const PasswordStep: Story = {
  name: "Password step",
  args: { card: passwordCard },
};

export const PasswordStepPhone: Story = {
  name: "Password step on a phone",
  args: { card: passwordCard, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const WrongPassword: Story = {
  name: "Wrong password",
  args: {
    card: {
      ...passwordCard,
      refusal: {
        code: "step_up.password_mismatch",
        detail: "That password doesn't match. Nothing was recorded.",
      },
    },
  },
};

export const Declining: Story = {
  name: "Declining",
  args: { card: { ...initialCardState, mode: "declining" } },
};

export const ApprovedReceipt: Story = {
  name: "Approved receipt",
  args: { model: approvalStepUpReceipt(false) },
};

export const DeclinedReceipt: Story = {
  name: "Declined receipt",
  args: { model: approvalStepUpReceipt(true) },
};

export const ReadOnly: Story = {
  name: "Read only",
  args: {
    model: {
      ...sampleApprovalStepUp,
      canApprove: false,
      canDecline: false,
      readOnly: true,
    },
  },
};

export const ControlApproval: Story = {
  name: "Control approval",
  args: { model: sampleControlApprovalStepUp },
  play: GateApproval.play,
};

export const ControlApprovalPhone: Story = {
  name: "Control approval on a phone",
  args: { model: sampleControlApprovalStepUp, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: GateApproval.play,
};

export const SpacelessControlApproval: Story = {
  name: "Spaceless control approval",
  args: { model: sampleSpacelessControlApprovalStepUp },
  play: GateApproval.play,
};
