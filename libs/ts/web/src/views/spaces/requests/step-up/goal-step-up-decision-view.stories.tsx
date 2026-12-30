import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn } from "storybook/test";
import { readToEnd } from "../../../../sample/story-read-first";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  goalDecisionReceipt,
  sampleGoalChangeNoStepUp,
  sampleGoalChangeStepUp,
  sampleGoalDecisionReadOnly,
  sampleGoalDecisionStale,
  sampleGoalDropStepUp,
  sampleGoalProposalStepUp,
  sampleGoalReversalStepUp,
} from "../../../../sample/goal-step-up";
import { GoalStepUpDecisionView } from "./goal-step-up-decision-view";
import { initialCardState } from "./rule-step-up-model";

const meta = {
  title: "Spaces/Requests/From a coding tool/Goal decision step-up",
  component: GoalStepUpDecisionView,
  parameters: { layout: "fullscreen" },
  args: {
    model: sampleGoalProposalStepUp,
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
      <GoalStepUpDecisionView
        {...args}
        card={card}
        onMode={(mode) => {
          setCard({ ...initialCardState, mode });
        }}
        onPassword={(password) => {
          setCard((current) => ({ ...current, password }));
        }}
        onApprove={() => {
          if (args.model.requiresStepUp) {
            setCard((current) => ({
              ...current,
              mode: "confirming",
              needsPassword: true,
            }));
          }
          args.onApprove();
        }}
      />
    );
  },
} satisfies Meta<typeof GoalStepUpDecisionView>;

export default meta;
type Story = StoryObj<typeof meta>;

export const ProposedGoal: Story = {
  name: "Proposed goal",
  args: { model: sampleGoalProposalStepUp },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("Proposed terms · version 2")).toBeVisible();
    await readToEnd(canvas);
    await expect(
      await canvas.findByRole("button", { name: "Approve" }),
    ).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Decline" })).toBeVisible();
  },
};

export const ProposedGoalPhone: Story = {
  name: "Proposed goal on a phone",
  args: { model: sampleGoalProposalStepUp, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: ProposedGoal.play,
};

export const ProposedChangeWithoutStepUp: Story = {
  name: "Proposed change without step-up",
  args: { model: sampleGoalChangeNoStepUp },
  play: async ({ canvas }) => {
    await expect(canvas.getByText(/claim/i)).toBeVisible();
    await readToEnd(canvas);
    await expect(
      await canvas.findByRole("button", { name: "Approve" }),
    ).toBeVisible();
  },
};

const passwordCard = {
  ...initialCardState,
  mode: "confirming" as const,
  needsPassword: true,
};

export const RewordedCheckPasswordStep: Story = {
  name: "Reworded check password step",
  args: {
    model: sampleGoalChangeStepUp,
    card: passwordCard,
  },
  play: async ({ canvas }) => {
    await expect(
      canvas.getByLabelText("Password", { exact: true }),
    ).toBeVisible();
    await readToEnd(canvas);
    await expect(
      await canvas.findByRole("button", { name: "Approve" }),
    ).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Back" })).toBeVisible();
  },
};

export const RewordedCheckPasswordStepPhone: Story = {
  name: "Reworded check password step on a phone",
  args: {
    model: sampleGoalChangeStepUp,
    card: passwordCard,
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
  play: RewordedCheckPasswordStep.play,
};

export const RewordedCheckWrongPassword: Story = {
  name: "Reworded check wrong password",
  args: {
    model: sampleGoalChangeStepUp,
    card: {
      ...passwordCard,
      refusal: {
        code: "step_up.password_mismatch",
        detail: "That password didn’t match.",
      },
    },
  },
};

export const ProposedDrop: Story = {
  name: "Proposed drop",
  args: { model: sampleGoalDropStepUp },
};

export const ReversingChange: Story = {
  name: "Reversing change",
  args: { model: sampleGoalReversalStepUp },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole("button", { name: "Dismiss" })).toBeVisible();
  },
};

export const DismissedReceipt: Story = {
  name: "Dismissed receipt",
  args: {
    model: goalDecisionReceipt(sampleGoalReversalStepUp, {
      decision: "decline_goal",
      channel: "on the step-up page",
      outcome: "Dismissed",
    }),
  },
};

export const ReadOnly: Story = {
  name: "Read-only",
  args: { model: sampleGoalDecisionReadOnly },
  play: async ({ canvas }) => {
    await expect(
      canvas.queryByRole("button", { name: "Approve" }),
    ).not.toBeInTheDocument();
    await expect(
      canvas.queryByRole("button", { name: "Decline" }),
    ).not.toBeInTheDocument();
  },
};

export const StaleWithReason: Story = {
  name: "Stale with reason",
  args: { model: sampleGoalDecisionStale },
  play: async ({ canvas }) => {
    await expect(canvas.getByText("G-1 is at terms v5")).toBeVisible();
  },
};

export const ApprovedReceiptFromCodingTool: Story = {
  name: "Approved receipt from coding tool",
  args: {
    model: goalDecisionReceipt(sampleGoalChangeStepUp, {
      decision: "approve_goal",
      channel: `on the step-up page, opened from ${sampleGoalChangeStepUp.opener?.kind === "tool" ? sampleGoalChangeStepUp.opener.name : ""}`,
    }),
  },
};

export const ApprovedReceiptFromCommandLine: Story = {
  name: "Approved receipt from command line",
  args: {
    model: goalDecisionReceipt(sampleGoalChangeStepUp, {
      decision: "approve_goal",
      channel: "on the step-up page",
    }),
  },
};

export const ApprovedReceiptOnTheWeb: Story = {
  name: "Approved receipt on the web",
  args: {
    model: goalDecisionReceipt(sampleGoalChangeNoStepUp, {
      decision: "approve_goal",
      channel: "on the web",
    }),
  },
};

export const GoalDroppedReceipt: Story = {
  name: "Goal dropped receipt",
  args: {
    model: goalDecisionReceipt(sampleGoalDropStepUp, {
      decision: "approve_goal",
      channel: "on the step-up page",
      outcome: "Goal dropped",
    }),
  },
};

export const DeclineReasonOpen: Story = {
  name: "Decline reason form open",
  args: {
    model: sampleGoalChangeNoStepUp,
    card: { ...initialCardState, mode: "declining" },
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByLabelText("Reason (optional)")).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Decline" })).toBeVisible();
    await expect(canvas.getByRole("button", { name: "Back" })).toBeVisible();
  },
};
