import type { Meta, StoryObj } from "@storybook/react-vite";
import { useState } from "react";
import { expect, fn } from "storybook/test";
import { SampleAppFrame } from "../../../../sample/frame-search";
import { readToEnd } from "../../../../sample/story-read-first";
import { sampleNavigation, sharedFrame } from "../../../../sample/frame";
import {
  approvalStepUpReceipt,
  sampleAnsweredElsewhereApprovalStepUp,
  sampleApprovalStepUp,
  sampleControlApprovalStepUp,
  sampleLongApprovalStepUp,
  sampleNoAmountApprovalStepUp,
  sampleSpacelessControlApprovalStepUp,
  sampleWithdrawnApprovalStepUp,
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
      <SampleAppFrame
        {...sharedFrame}
        area="inbox"
        spaceId={args.model.spaceId}
        origin={{ phone: args.phone }}
        onNavigate={() => {}}
        onSignOut={() => {}}
        onCreateSpace={() => {}}
        hideDesktopHeader
        phonePage={args.phone ? "full" : undefined}
        singleKeyShortcuts
        scrollPhoneWorkspace
      >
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
      </SampleAppFrame>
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

export const DetailsOpen: Story = {
  name: "Gate approval details open",
  args: { detailsOpen: true },
};

export const DetailsOpenPhone: Story = {
  name: "Gate approval details open on a phone",
  args: { detailsOpen: true, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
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

export const WrongPasswordPhone: Story = {
  name: "Wrong password on a phone",
  args: {
    phone: true,
    card: {
      ...passwordCard,
      refusal: {
        code: "step_up.password_mismatch",
        detail: "That password doesn't match. Nothing was recorded.",
      },
    },
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Declining: Story = {
  name: "Declining",
  args: { card: { ...initialCardState, mode: "declining" } },
};

export const DecliningPhone: Story = {
  name: "Declining on a phone",
  args: { phone: true, card: { ...initialCardState, mode: "declining" } },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ApprovedReceipt: Story = {
  name: "Approved receipt",
  args: {
    model: approvalStepUpReceipt(false),
    nextRequestHref: "/rowanfield/inbox?request=R-34",
  },
};

export const ApprovedReceiptPhone: Story = {
  name: "Approved receipt on a phone",
  args: {
    model: approvalStepUpReceipt(false),
    nextRequestHref: "/rowanfield/inbox?request=R-34",
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const ApprovedNoNext: Story = {
  name: "Approved receipt without next request",
  args: { model: approvalStepUpReceipt(false) },
};

export const DeclinedReceipt: Story = {
  name: "Declined receipt",
  args: {
    model: approvalStepUpReceipt(true),
    nextRequestHref: "/rowanfield/inbox?request=R-34",
  },
};

export const DeclinedReceiptPhone: Story = {
  name: "Declined receipt on a phone",
  args: {
    model: approvalStepUpReceipt(true),
    nextRequestHref: "/rowanfield/inbox?request=R-34",
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const AnsweredElsewhere: Story = {
  name: "Already answered elsewhere",
  args: {
    model: sampleAnsweredElsewhereApprovalStepUp,
    nextRequestHref: "/rowanfield/inbox?request=R-34",
  },
};

export const AnsweredElsewherePhone: Story = {
  name: "Already answered elsewhere on a phone",
  args: {
    model: sampleAnsweredElsewhereApprovalStepUp,
    nextRequestHref: "/rowanfield/inbox?request=R-34",
    phone: true,
  },
  globals: { viewport: { value: "phone", isRotated: false } },
};

export const Withdrawn: Story = {
  name: "Withdrawn",
  args: {
    model: sampleWithdrawnApprovalStepUp,
  },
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

export const Loading: Story = {
  name: "Loading",
  args: { loading: true },
};

export const Failed: Story = {
  name: "Refresh failed",
  args: { refreshFailed: true },
};

export const NoAmount: Story = {
  name: "Approval without an amount",
  args: { model: sampleNoAmountApprovalStepUp },
  play: GateApproval.play,
};

export const LongManyFacts: Story = {
  name: "Long names and many facts",
  args: { model: sampleLongApprovalStepUp },
};

export const LongManyFactsPhone: Story = {
  name: "Long names and many facts on a phone",
  args: { model: sampleLongApprovalStepUp, phone: true },
  globals: { viewport: { value: "phone", isRotated: false } },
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
